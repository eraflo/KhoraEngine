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

//! An imprint seen against its stamp: which imprint an entity belongs to,
//! what its stamp says, and writing its overrides back into the stamp.
//! See the book: concepts/stamps.md, "Seeing and editing overrides".

use std::collections::{HashMap, HashSet};

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use super::super::apply::{apply, Identity, LoadFailure};
use super::super::capture::{capture_subtree_reporting, SaveError};
use super::super::encoding::CompactEncoding;
use super::super::file::write_scene_file;
use super::super::record::ReportEntry;
use super::super::save::scene_as_read;
use super::super::scene_record::SceneRecord;
use super::applying::Applying;
use super::rekey::members;
use super::sources::Except;
use super::sources::ReadOnce;
use super::{
    collapse, expand, read_stamp, record_from, rows_of, stamp_under, Stack, StampSource, MEMBER,
};
use crate::ecs::World;

/// The imprint an entity belongs to: its root in the live world and
/// the stamp it links to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImprintOf {
    /// The imprint root, in the live world.
    pub root: EntityId,
    /// The stamp the root links to.
    pub stamp: AssetUUID,
}

/// What of an imprint is written into its stamp.
#[derive(Debug, Clone, PartialEq)]
pub enum StampApply {
    /// One field of one component of a member, by its path from the
    /// component's root.
    Field {
        /// The member, in the live world.
        entity: EntityId,
        /// The component's registered name.
        component: String,
        /// Field names from the component's root.
        path: Vec<String>,
    },
    /// One component of a member, whole.
    Component {
        /// The member, in the live world.
        entity: EntityId,
        /// The component's registered name.
        component: String,
    },
    /// Every value override of the imprint, and every component added to or
    /// removed from a member.
    Imprint,
}

/// Returns a scratch world holding `imprint`'s stamp expanded under the root's identity.
///
/// Each member is found there by its persistent id, with the stamp's values.
///
/// # Errors
/// The imprint root is not alive, or the stamp cannot be expanded.
pub fn stamp_world(
    world: &World,
    imprint: &ImprintOf,
    stamps: &dyn StampSource,
) -> Result<World, LoadFailure> {
    let root = world
        .persistent_id(imprint.root)
        .ok_or_else(|| LoadFailure::new("the imprint root is not alive".to_owned()))?;
    // The stamp as the imprint compares against it: nothing is loaded from
    // it, so what reading it adapted is not reported.
    let (base, _) = stamp_under(
        imprint.stamp,
        root,
        &ReadOnce::new(stamps),
        &mut Stack::new(),
    )?;
    let mut scratch = World::new();
    apply(&mut scratch, &base, Identity::Keep)?;
    Ok(scratch)
}

/// Returns `imprint`'s stamp with `what` written into it from the live world.
///
/// The record is what the stamp's file is to hold: the stamp's own ids, its
/// nested imprints as links, never a link to itself. Applying the whole
/// imprint writes neither the root's placement nor any member's parent; a
/// component or field applied alone is written as named. A reference to an
/// entity outside the stamp, other than a parent, is written as naming none.
/// See the book: concepts/stamps.md, "Seeing and editing overrides".
///
/// # Errors
/// The imprint's root is not alive, the stamp cannot be read, its file is newer
/// than what the imprint was laid from, the imprint cannot be captured, an entity
/// is not part of the imprint, or a parent would name an entity outside the stamp.
pub fn apply_to_stamp(
    world: &World,
    imprint: &ImprintOf,
    what: &StampApply,
    stamps: &dyn StampSource,
) -> Result<SceneRecord, SaveError> {
    apply_to_stamp_reporting(world, imprint, what, stamps).map(|(record, _)| record)
}

/// Returns `imprint`'s stamp as [`apply_to_stamp`] does, and what the apply left out.
///
/// A member's value only the session holds (a mesh made in code) cannot go
/// into a stamp file: applying the whole imprint keeps what the stamp held
/// for that component, and reports it
/// [`ReportKind::NotSaved`](super::super::record::ReportKind::NotSaved) on the
/// member, by its live id.
///
/// A component applied alone is refused when it holds such a value; a field
/// applied alone only when the value it writes holds one, whatever the
/// component's other fields hold.
///
/// # Errors
/// As [`apply_to_stamp`]; also when a component or field applied alone holds
/// a value only the session holds.
pub fn apply_to_stamp_reporting(
    world: &World,
    imprint: &ImprintOf,
    what: &StampApply,
    stamps: &dyn StampSource,
) -> Result<(SceneRecord, Vec<ReportEntry>), SaveError> {
    let unread = |failure: LoadFailure| SaveError::Stamp(failure.message);
    let stamps = ReadOnce::new(stamps);
    let root = world
        .persistent_id(imprint.root)
        .ok_or(SaveError::NoSuchEntity(imprint.root))?;

    // The stamp in its own ids, expanded, and where each member of the live
    // imprint sits in it.
    let record = read_stamp(imprint.stamp, &stamps, &Stack::new()).map_err(unread)?;
    refuse_a_newer_file(imprint.stamp, &record, &stamps)?;
    // As this build reads it — today's names and types, nothing retired — so
    // what is written back is the stamp as it now is, whatever was applied.
    let (local, _) = scene_as_read(&expand(&record, &stamps).map_err(unread)?, &record.declared)
        .map_err(unread)?;
    let stamp_root = record.entities[0];
    let to_local: HashMap<PersistentId, PersistentId> =
        members(imprint.stamp, root, &stamps, &mut Stack::new())
            .map_err(unread)?
            .into_iter()
            .map(|(path, live)| {
                let local = path[1..]
                    .iter()
                    .fold(path[0], |outer, inner| PersistentId::within(outer, *inner));
                (live, local)
            })
            .collect();
    let in_stamp: HashSet<PersistentId> = local.entities.iter().copied().collect();

    let (live, left_out) = capture_subtree_reporting(world, imprint.root)?;
    let mut applying = Applying {
        world,
        root: imprint.root,
        stamp_root,
        rows: rows_of(&local),
        live_rows: HashMap::new(),
        to_local,
        in_stamp,
        left_out,
    };
    applying.live_rows = applying.rekeyed(&live);
    if let StampApply::Field { component, .. } | StampApply::Component { component, .. } = what {
        if component == MEMBER {
            return Err(SaveError::Stamp(
                "what ties a member to its imprint is not the stamp's to hold".to_owned(),
            ));
        }
    }
    let mut reported = Vec::new();
    match what {
        StampApply::Field {
            entity,
            component,
            path,
        } => applying.field(*entity, component, path)?,
        StampApply::Component { entity, component } => applying.component(*entity, component)?,
        StampApply::Imprint => reported = applying.whole(),
    }

    let written = record_from(local.entities.clone(), applying.rows, &[&local, &live]);
    let record = collapse(
        &written,
        &Except {
            source: &stamps,
            written: imprint.stamp,
        },
    )?;
    Ok((record, reported))
}

/// Refuses to write over the file of `stamp` when it is not the `laid` one the imprint stands on.
fn refuse_a_newer_file(
    stamp: AssetUUID,
    laid: &SceneRecord,
    stamps: &dyn StampSource,
) -> Result<(), SaveError> {
    let filed = stamps.stamp_now(stamp).map_err(SaveError::Stamp)?;
    if is_same_file(laid, &filed)? {
        return Ok(());
    }
    Err(SaveError::Stamp(
        "its file changed since the imprint was laid from it: apply once the imprint follows it"
            .to_owned(),
    ))
}

/// Returns whether both records are written as the same file.
///
/// # Errors
/// One of them cannot be written.
fn is_same_file(a: &SceneRecord, b: &SceneRecord) -> Result<bool, SaveError> {
    // Written only when they look different: a NaN is not equal to itself.
    if a == b {
        return Ok(true);
    }
    let bytes = |record| {
        write_scene_file(record, &CompactEncoding)
            .map(|file| file.to_bytes())
            .map_err(|error| SaveError::Encoding(error.to_string()))
    };
    Ok(bytes(a)? == bytes(b)?)
}
