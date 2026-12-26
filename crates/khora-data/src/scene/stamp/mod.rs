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

//! Stamps and duplicates: a subtree written down and brought back fresh.
//!
//! An imprint is collapsed to a link and its differences on save, and expanded
//! from the stamp as it stands at load time.
//! See the book: concepts/stamps.md, "A link, not a copy".

use std::collections::{HashMap, HashSet};

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_core::scene::SceneFile;

use super::apply::{apply, prepare_given, readings, Applied, Identity, LoadFailure};
use super::capture::{capture_subtree_in_session, capture_subtree_reporting, SaveError};
use super::declared::described;
use super::encoding::CompactEncoding;
use super::entity_refs::parent_in;
use super::file::{read_scene_file, write_scene_file};
use super::record::{to_record, EntityRef, LoadReport, Record, ReferenceWriter, ReportEntry};
use super::save::{
    about_what_loads, components_of, compose_reporting, delta_between, owned, Pages, SaveRecord,
};
use super::scene_record::{ImprintRecord, SceneRecord};
use super::session_only_read::SessionOnlyRead;
use crate::ecs::{Imprint, SerializableImprint, World};

mod catalog;
mod except;
mod library;
mod overrides;
mod rekey;
mod siblings;
mod sources;
mod stamp_asset;

pub use catalog::StampCatalog;
pub use library::StampLibrary;
pub use overrides::{
    apply_to_stamp, apply_to_stamp_reporting, imprint_of, stamp_world, ImprintOf, StampApply,
};
use rekey::{members, moved_record, rekeyed};
use siblings::{children_of, restore_sibling_order};
use sources::{Except, ReadOnce};
pub use stamp_asset::StampAsset;

/// The registered name of the component linking an imprint root to its stamp.
const LINK: &str = "Imprint";

/// Where the stamps a record links to are read from.
pub trait StampSource {
    /// Returns the record of the stamp `id` as its file holds it, nested imprints collapsed.
    ///
    /// # Errors
    /// Why the stamp cannot be read.
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String>;
}

/// A source with no stamp at all: every link is missing.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoStamps;

impl StampSource for NoStamps {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        Err(format!("no stamp source to read the stamp {id} from"))
    }
}

fn failed(message: String) -> LoadFailure {
    LoadFailure {
        message,
        report: LoadReport::default(),
    }
}

/// The stamps being expanded, outermost first: one met again contains itself.
type Stack = Vec<AssetUUID>;

/// Reads the stamp `id`, refusing one that contains itself.
fn read_stamp(
    id: AssetUUID,
    stamps: &dyn StampSource,
    stack: &Stack,
) -> Result<SceneRecord, LoadFailure> {
    if stack.contains(&id) {
        return Err(failed(format!("the stamp {id} contains itself")));
    }
    let record = stamps
        .stamp(id)
        .map_err(|error| failed(format!("the stamp {id} cannot be read: {error}")))?;
    if record.entities.is_empty() {
        return Err(failed(format!("the stamp {id} holds no entity")));
    }
    Ok(record)
}

fn link_to(stamp: AssetUUID) -> Record {
    struct NoEntities;
    impl ReferenceWriter for NoEntities {
        fn write_entity(&mut self, _entity: EntityId) -> EntityRef {
            EntityRef::Outside
        }
    }
    to_record(
        &SerializableImprint::from(Imprint { stamp }),
        &mut NoEntities,
    )
    .unwrap_or(Record::Asset(stamp))
}

fn linked(value: &Record) -> Option<AssetUUID> {
    match value {
        Record::Asset(id) => Some(*id),
        Record::Struct { fields, .. } => fields
            .iter()
            .find(|(name, _)| name == "stamp")
            .and_then(|(_, value)| linked(value)),
        Record::Map(entries) => entries
            .iter()
            .find(|(key, _)| matches!(key, Record::Str(name) if name == "stamp"))
            .and_then(|(_, value)| linked(value)),
        Record::Newtype { value, .. } => linked(value),
        _ => None,
    }
}

/// Returns `stamp` expanded as an unchanged imprint rooted at `root`.
///
/// The link is left off the root: it is the imprint's to carry.
fn stamp_under(
    stamp: AssetUUID,
    root: PersistentId,
    stamps: &dyn StampSource,
    stack: &mut Stack,
) -> Result<(SceneRecord, Vec<ReportEntry>), LoadFailure> {
    let record = read_stamp(stamp, stamps, stack)?;
    let stamp_root = record.entities[0];
    let mut map: HashMap<PersistentId, PersistentId> = record
        .entities
        .iter()
        .chain(record.pages.iter().flat_map(|page| page.rows.iter()))
        .map(|id| (*id, rekeyed(*id, stamp_root, root)))
        .collect();
    stack.push(stamp);
    let keyed = moved_record(&record, &mut map, stamps, stack)?;
    let (expanded, report) = expand_in(&keyed, stamps, stack)?;
    stack.pop();
    let mut rows = rows_of(&expanded);
    if let Some(components) = rows.get_mut(&root) {
        components.retain(|(name, _)| name != LINK);
    }
    Ok((
        record_from(expanded.entities.clone(), rows, &[&expanded]),
        report,
    ))
}

fn rows_of(record: &SceneRecord) -> HashMap<PersistentId, Vec<(String, Record)>> {
    components_of(record)
        .into_iter()
        .map(|(id, components)| (id, owned(&components)))
        .collect()
}

/// Returns a record of `entities` with their components from `rows`.
///
/// Script-declared components are described as the records in `from` describe them.
fn record_from(
    entities: Vec<PersistentId>,
    mut rows: HashMap<PersistentId, Vec<(String, Record)>>,
    from: &[&SceneRecord],
) -> SceneRecord {
    let mut pages = Pages::default();
    for id in &entities {
        if let Some(components) = rows.remove(id) {
            pages.push(*id, components);
        }
    }
    SceneRecord {
        declared: described(
            &pages.pages,
            from.iter().flat_map(|record| record.declared.iter()),
        ),
        entities,
        pages: pages.pages,
        imprints: Vec::new(),
    }
}

/// Returns `record` with its imprints expanded, and what the merges left out.
fn expand_in(
    record: &SceneRecord,
    stamps: &dyn StampSource,
    stack: &mut Stack,
) -> Result<(SceneRecord, Vec<ReportEntry>), LoadFailure> {
    if record.imprints.is_empty() {
        return Ok((record.clone(), Vec::new()));
    }
    let mut rows = rows_of(record);
    let mut laid_out: HashMap<PersistentId, Vec<PersistentId>> = HashMap::new();
    let mut report = Vec::new();
    let mut sources = Vec::new();
    for imprint in &record.imprints {
        let (base, inside) = stamp_under(imprint.stamp, imprint.root, stamps, stack)?;
        // Read as the record linking to it declares its components: that
        // record's declarations describe every cell once expanded.
        let (base, rekinded) = super::asset_kinds::read_as(base, &record.declared);
        let (composed, left_out) = compose_reporting(&base, &imprint.delta)?;
        report.extend(inside);
        report.extend(rekinded);
        report.extend(left_out);
        sources.push(base);
        sources.push(composed.clone());
        let mut members = rows_of(&composed);
        let root = members.entry(imprint.root).or_default();
        root.retain(|(name, _)| name != LINK);
        root.push((LINK.to_owned(), link_to(imprint.stamp)));
        rows.extend(members);
        laid_out.insert(imprint.root, composed.entities);
    }

    let mut entities = Vec::new();
    let mut seen = HashSet::new();
    for id in &record.entities {
        lay(*id, &mut laid_out, &mut seen, &mut entities);
    }
    for imprint in &record.imprints {
        lay(imprint.root, &mut laid_out, &mut seen, &mut entities);
    }
    // Where an imprint's entities sit among others' children: the author's
    // own children of a member, a member moved under an entity of the scene.
    for imprint in &record.imprints {
        restore_sibling_order(&mut entities, &rows, &imprint.delta.order);
    }
    // The record being opened last: its declarations win, every cell saying
    // what it holds whichever its stamp was saved under.
    sources.push(record.clone());
    let sources: Vec<&SceneRecord> = sources.iter().collect();
    Ok((record_from(entities, rows, &sources), report))
}

/// Lays `id`'s imprint out where its root stands, into `entities`.
///
/// An imprint whose layout names another's root lays that one out there too.
fn lay(
    id: PersistentId,
    laid_out: &mut HashMap<PersistentId, Vec<PersistentId>>,
    seen: &mut HashSet<PersistentId>,
    entities: &mut Vec<PersistentId>,
) {
    match laid_out.remove(&id) {
        Some(layout) => {
            for each in layout {
                if each == id {
                    if seen.insert(id) {
                        entities.push(id);
                    }
                } else {
                    lay(each, laid_out, seen, entities);
                }
            }
        }
        None => {
            if seen.insert(id) {
                entities.push(id);
            }
        }
    }
}

/// Returns `record` with every imprint it links to expanded from `stamps`.
///
/// See the book: concepts/stamps.md, "Identity inside an imprint".
///
/// # Errors
/// A missing stamp, or one that contains itself, refuses the whole record.
pub fn expand(record: &SceneRecord, stamps: &dyn StampSource) -> Result<SceneRecord, LoadFailure> {
    expand_reporting(record, stamps).map(|(record, _)| record)
}

/// Does [`expand`], and returns what the merges left out.
///
/// That is what an imprint changed that its stamp does not have: the stamp's
/// removal wins.
///
/// # Errors
/// As [`expand`].
pub fn expand_reporting(
    record: &SceneRecord,
    stamps: &dyn StampSource,
) -> Result<(SceneRecord, Vec<ReportEntry>), LoadFailure> {
    let (expanded, report) = expand_in(record, &ReadOnce::new(stamps), &mut Stack::new())?;
    let report = about_what_loads(&expanded, report);
    Ok((expanded, report))
}

/// Returns `record` with each outermost imprint written as a link and its differences.
///
/// A nested imprint is part of its outer imprint's differences. An imprint
/// whose stamp cannot be read is written whole, its link kept on its root.
/// See the book: concepts/stamps.md, "When a stamp cannot be read".
///
/// # Errors
/// An imprint's differences from its stamp cannot be written.
pub fn collapse(record: &SceneRecord, stamps: &dyn StampSource) -> Result<SceneRecord, SaveError> {
    let stamps = ReadOnce::new(stamps);
    let rows = rows_of(record);
    let roots: Vec<(PersistentId, AssetUUID)> = record
        .entities
        .iter()
        .filter_map(|id| {
            rows.get(id)?
                .iter()
                .find(|(name, _)| name == LINK)
                .and_then(|(_, value)| linked(value))
                .map(|stamp| (*id, stamp))
        })
        .collect();
    if roots.is_empty() {
        return Ok(record.clone());
    }

    let position: HashMap<PersistentId, usize> = record
        .entities
        .iter()
        .enumerate()
        .map(|(at, id)| (*id, at))
        .collect();
    let mut membership: Vec<(PersistentId, AssetUUID, HashSet<PersistentId>)> = Vec::new();
    for (root, stamp) in &roots {
        match members(*stamp, *root, &stamps, &mut Stack::new()) {
            Ok(all) => {
                let ids = all
                    .into_iter()
                    .map(|(_, id)| id)
                    .filter(|id| position.contains_key(id))
                    .collect();
                membership.push((*root, *stamp, ids));
            }
            Err(failure) => log::warn!(
                "an imprint is written whole, not as a link: {}",
                failure.message
            ),
        }
    }
    // Outermost only: an imprint inside another is part of its differences.
    let outer: Vec<&(PersistentId, AssetUUID, HashSet<PersistentId>)> = membership
        .iter()
        .filter(|(root, _, _)| {
            !membership
                .iter()
                .any(|(other, _, ids)| other != root && ids.contains(root))
        })
        .collect();

    let scene_children = children_of(&record.entities, &rows);
    let mut taken: HashSet<PersistentId> = HashSet::new();
    let mut imprints = Vec::new();
    for (root, stamp, ids) in outer {
        // Expanded only to compare the imprint against: nothing is loaded
        // from it, so what reading it adapted is not reported.
        let base = match stamp_under(*stamp, *root, &stamps, &mut Stack::new()) {
            Ok((base, _)) => base,
            Err(failure) => {
                log::warn!(
                    "an imprint is written whole, not as a link: {}",
                    failure.message
                );
                continue;
            }
        };
        let mut now_rows: HashMap<PersistentId, Vec<(String, Record)>> = ids
            .iter()
            .filter_map(|id| rows.get(id).map(|components| (*id, components.clone())))
            .collect();
        if let Some(components) = now_rows.get_mut(root) {
            components.retain(|(name, _)| name != LINK);
        }
        let mut in_order: Vec<PersistentId> = ids.iter().copied().collect();
        in_order.sort_by_key(|id| position[id]);
        let now = record_from(in_order.clone(), now_rows, &[record]);
        let mut delta = delta_between(*stamp, &base, &now)?;

        // Sibling order is written only where it is not the stamp's (children
        // reordered or added by the author, a member moved under a scene
        // entity), so a stamp that reorders its own entities is followed.
        let base_children = children_of(&base.entities, &rows_of(&base));
        let mut parents: Vec<PersistentId> = in_order
            .iter()
            .filter(|id| *id != root)
            .filter_map(|id| rows.get(id).and_then(|components| parent_in(components)))
            .collect();
        parents.extend(in_order.iter().copied());
        let mut order = Vec::new();
        let mut done = HashSet::new();
        for parent in parents {
            if !done.insert(parent) {
                continue;
            }
            let Some(siblings) = scene_children.get(&parent) else {
                continue;
            };
            let as_stamp = siblings.iter().all(|id| ids.contains(id))
                && base_children.get(&parent).is_some_and(|stamp| {
                    stamp
                        .iter()
                        .filter(|id| siblings.contains(id))
                        .eq(siblings.iter())
                });
            if !as_stamp {
                order.extend(siblings.iter().copied());
            }
        }
        delta.order = order;

        taken.extend(ids.iter().copied());
        imprints.push(ImprintRecord {
            root: *root,
            stamp: *stamp,
            delta,
        });
    }

    // The roots stay in the scene's order — where each imprint is laid out
    // again — and lose their rows with every other member's.
    let roots_kept: HashSet<PersistentId> = imprints.iter().map(|imprint| imprint.root).collect();
    let entities: Vec<PersistentId> = record
        .entities
        .iter()
        .filter(|id| roots_kept.contains(id) || !taken.contains(id))
        .copied()
        .collect();
    let plain: HashMap<PersistentId, Vec<(String, Record)>> = rows
        .into_iter()
        .filter(|(id, _)| !taken.contains(id))
        .collect();
    let mut collapsed = record_from(entities, plain, &[record]);
    collapsed.imprints = imprints;
    Ok(collapsed)
}

/// Brings `record` into `world` with fresh identities and returns them, in its order.
///
/// Plain entities and imprint roots take new authored ids; members take the
/// ids derived from their imprint's new root.
/// Brings `record` into `world` under fresh ids, through `bring`, and returns
/// its entities' new ids and what the load adapted.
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

/// Brings `stamp` into `world` as a new linked imprint and returns its root.
///
/// The root takes a fresh authored id; members take ids derived from it.
///
/// # Errors
/// The stamp cannot be expanded; `world` is then left as it was.
pub fn lay_stamp(
    world: &mut World,
    stamp: AssetUUID,
    stamps: &dyn StampSource,
) -> Result<EntityId, LoadFailure> {
    let root = PersistentId::random_authored();
    let expanded = expand(&one_imprint(root, stamp), stamps)?;
    apply(world, &expanded, Identity::Keep)?;
    world
        .entity_with_id(root)
        .ok_or_else(|| failed(format!("the stamp {stamp} brought no root")))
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
        super::kept::Kept::Scene,
        None,
        SessionOnlyRead::Kept,
    )?;
    Ok(prepared.commit(world, identity))
}

/// Returns a record holding only an unchanged imprint of `stamp` rooted at `root`.
fn one_imprint(root: PersistentId, stamp: AssetUUID) -> SceneRecord {
    SceneRecord {
        declared: Vec::new(),
        entities: vec![root],
        pages: Vec::new(),
        imprints: vec![ImprintRecord {
            root,
            stamp,
            delta: SaveRecord {
                base: stamp,
                order: Vec::new(),
                destroyed: Vec::new(),
                created: Vec::new(),
                removed: Vec::new(),
                changes: SceneRecord::default(),
                before: SceneRecord::default(),
            },
        }],
    }
}

/// Brings `stamp` into `world` as a new linked imprint rooted at the reserved `entity`.
///
/// The root takes a fresh created identity, its members ids within it.
/// Returns every entity of the imprint, in the stamp's order.
///
/// # Errors
/// `entity` is not an id the world's reserver handed out and nothing committed,
/// or the stamp cannot be expanded. `world` is then left as it was.
pub fn lay_stamp_at(
    world: &mut World,
    entity: EntityId,
    stamp: AssetUUID,
    stamps: &dyn StampSource,
) -> Result<Vec<EntityId>, LoadFailure> {
    world.settle_reservations();
    let reserved = world.nowhere_entity() != Some(entity)
        && !world.contains(entity)
        && world.reserver().is_handed(entity);
    if !reserved {
        return Err(failed(format!(
            "{entity:?} is no id this world reserved for a spawn"
        )));
    }
    // A created identity, as every entity the game brings into being has.
    let root = world.next_created_id();
    let expanded = expand(&one_imprint(root, stamp), stamps)?;
    let prepared = super::apply::prepare_at(world, &expanded, (root, entity))?;
    let made = prepared.reserved();
    prepared.commit(world, Identity::Keep);
    // Committed: no spawn may take it again, and the frame's end does not
    // give it back.
    world.reserver().take_handed(entity);
    Ok(made)
}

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

/// Does [`serialize_subtree`], and returns what the file left out.
///
/// # Errors
/// As [`serialize_subtree`].
pub fn serialize_subtree_reporting(
    world: &World,
    root: EntityId,
    stamps: &dyn StampSource,
) -> Result<(Vec<u8>, Vec<ReportEntry>), SaveError> {
    let (record, left_out) = capture_subtree_reporting(world, root)?;
    let record = collapse(&record, stamps)?;
    write_scene_file(&record, &CompactEncoding)
        .map(|file| (file.to_bytes(), left_out))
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
    let record =
        capture_subtree_in_session(world, root).map_err(|error| failed(error.to_string()))?;
    // An imprint inside is copied as an imprint of the same stamp.
    let record = collapse(&record, stamps).map_err(|error| failed(error.to_string()))?;
    let (ids, report) = bring_fresh(world, &record, stamps, apply_in_session)?;
    let copy = ids
        .first()
        .and_then(|root| world.entity_with_id(*root))
        .ok_or_else(|| failed("the subtree holds no entity".to_owned()))?;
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
    let file = SceneFile::from_bytes(bytes).map_err(|error| failed(format!("{error:?}")))?;
    let record = read_scene_file(&file).map_err(|error| failed(error.to_string()))?;
    let (ids, _) = bring_fresh(world, &record, stamps, apply)?;
    ids.first()
        .and_then(|root| world.entity_with_id(*root))
        .ok_or_else(|| failed("the stamp holds no entity".to_owned()))
}
