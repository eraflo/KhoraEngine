// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! A subtree of a world written to a file, copied, and brought back under fresh ids.

use std::collections::HashMap;

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_core::scene::SceneFile;

use super::super::apply::{apply, prepare_given, readings, Applied, Identity, LoadFailure};
use super::super::capture::{capture_subtree_in_session, capture_subtree_reporting, SaveError};
use super::super::encoding::CompactEncoding;
use super::super::file::{read_scene_file, write_scene_file};
use super::super::kept::Kept;
use super::super::record::{LoadReport, ReportEntry};
use super::super::scene_record::SceneRecord;
use super::super::session_only_read::SessionOnlyRead;
use super::super::ties::Ties;
use super::rekey::moved_record;
use super::sources::AsLaid;
use super::sources::Except;
use super::sources::ReadOnce;
use super::{collapse, collapse_reporting, expand, Stack, StampSource};
use crate::ecs::World;

/// Returns `root` and everything under it as the bytes of a scene file.
///
/// An imprint inside is written as a link to its stamp, read from
/// `stamps`, or whole when the stamp cannot be read.
///
/// # Errors
/// The subtree cannot be captured or collapsed, or the file cannot be encoded.
pub fn serialize_subtree(
    world: &World,
    root: EntityId,
    stamps: &dyn StampSource,
) -> Result<Vec<u8>, SaveError> {
    serialize_subtree_reporting(world, root, stamps).map(|(bytes, _)| bytes)
}

/// Does [`serialize_subtree`] for the file of the stamp `written`.
///
/// An imprint of `written`, or of a stamp containing it, is written whole,
/// never as a link to the file it is written into.
///
/// # Errors
/// As [`serialize_subtree`].
pub fn serialize_stamp(
    world: &World,
    root: EntityId,
    written: AssetUUID,
    stamps: &dyn StampSource,
) -> Result<Vec<u8>, SaveError> {
    serialize_stamp_reporting(world, root, written, stamps).map(|(bytes, _)| bytes)
}

/// Does [`serialize_subtree`], and returns what the file left out and the imprints written whole.
///
/// # Errors
/// As [`serialize_subtree`].
pub fn serialize_subtree_reporting(
    world: &World,
    root: EntityId,
    stamps: &dyn StampSource,
) -> Result<(Vec<u8>, Vec<ReportEntry>), SaveError> {
    let (record, mut report) = capture_subtree_reporting(world, root)?;
    let (record, whole) = collapse_reporting(&record, stamps, &report)?;
    report.extend(whole);
    write_scene_file(&record, &CompactEncoding)
        .map(|file| (file.to_bytes(), report))
        .map_err(|error| SaveError::Encoding(error.to_string()))
}

/// Does [`serialize_stamp`], and returns what the file left out.
///
/// # Errors
/// As [`serialize_stamp`].
pub fn serialize_stamp_reporting(
    world: &World,
    root: EntityId,
    written: AssetUUID,
    stamps: &dyn StampSource,
) -> Result<(Vec<u8>, Vec<ReportEntry>), SaveError> {
    serialize_subtree_reporting(
        world,
        root,
        &Except {
            source: stamps,
            written,
        },
    )
}

/// Copies `root` and everything under it within `world`, and returns the copy's root and its report.
///
/// The copy takes fresh ids, and an imprint inside it is copied as an
/// imprint of the same stamp, read from `stamps`. It never leaves the
/// session, so it keeps what only the session holds (a mesh made in code), as
/// a snapshot does; [`serialize_subtree`], which writes a file, leaves it out.
///
/// # Errors
/// The subtree cannot be captured or brought in; `world` is then left as it was.
pub fn copy_subtree(
    world: &mut World,
    root: EntityId,
    stamps: &dyn StampSource,
) -> Result<(EntityId, LoadReport), LoadFailure> {
    let record = capture_subtree_in_session(world, root)
        .map_err(|error| LoadFailure::new(error.to_string()))?;
    // An imprint inside is copied as an imprint of the same stamp, on the revision
    // it stands on: nothing is written, so its file has no need to read.
    let record =
        collapse(&record, &AsLaid(stamps)).map_err(|error| LoadFailure::new(error.to_string()))?;
    let (ids, report) = bring_fresh(world, &record, stamps, apply_in_session)?;
    let copy = ids
        .first()
        .and_then(|root| world.entity_with_id(*root))
        .ok_or_else(|| LoadFailure::new("the subtree holds no entity".to_owned()))?;
    Ok((copy, report))
}

/// Brings a subtree written by [`serialize_subtree`] into `world` and returns its root.
///
/// Plain entities and imprint roots take new authored ids; an imprint's
/// members take the ids derived from its new root.
///
/// # Errors
/// The bytes are not a scene file, its record does not read or cannot be
/// brought in, or it holds no entity. `world` is then left as it was.
pub fn instantiate_subtree(
    world: &mut World,
    bytes: &[u8],
    stamps: &dyn StampSource,
) -> Result<EntityId, LoadFailure> {
    let file =
        SceneFile::from_bytes(bytes).map_err(|error| LoadFailure::new(format!("{error:?}")))?;
    let record = read_scene_file(&file).map_err(|error| LoadFailure::new(error.to_string()))?;
    let (ids, _) = bring_fresh(world, &record, stamps, apply)?;
    ids.first()
        .and_then(|root| world.entity_with_id(*root))
        .ok_or_else(|| LoadFailure::new("the stamp holds no entity".to_owned()))
}

/// Brings `record` into `world` through `bring`, under fresh ids.
///
/// Returns its entities' new ids, in its order, and what the load adapted. Plain
/// entities and imprint roots take new authored ids; members take the ids derived
/// from their imprint's new root.
fn bring_fresh(
    world: &mut World,
    record: &SceneRecord,
    stamps: &dyn StampSource,
    bring: fn(&mut World, &SceneRecord, Identity) -> Result<Applied, LoadFailure>,
) -> Result<(Vec<PersistentId>, LoadReport), LoadFailure> {
    let stamps = ReadOnce::new(stamps);
    let mut map: HashMap<PersistentId, PersistentId> = record
        .entities
        .iter()
        .chain(record.pages.iter().flat_map(|page| page.rows.iter()))
        .chain(record.imprints.iter().map(|imprint| &imprint.root))
        .map(|id| (*id, PersistentId::random_authored()))
        .collect();
    let fresh = moved_record(record, &mut map, &stamps, &mut Stack::new())?;
    let expanded = expand(&fresh, &stamps)?;
    let applied = bring(world, &expanded, Identity::Keep)?;
    Ok((fresh.entities, applied.report))
}

/// Brings `record`, a copy made within this session, into `world`, atomically.
///
/// A value only the session holds (a mesh made in code) is kept, as a snapshot
/// keeps it: the record never left the session.
fn apply_in_session(
    world: &mut World,
    record: &SceneRecord,
    identity: Identity,
) -> Result<Applied, LoadFailure> {
    let (catalog, hold) = readings(world, record.entities.len());
    let prepared = prepare_given(
        &catalog,
        hold,
        record,
        Kept::Scene,
        Ties::default(),
        SessionOnlyRead::Kept,
    )?;
    Ok(prepared.commit(world, identity))
}
