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

use super::apply::LoadFailure;
use super::capture::SaveError;
use super::declared::described;
use super::dormant::without_gaps;
use super::entity_refs::parent_in;
use super::pages::{components_of, owned, Pages};
use super::record::{to_record, EntityRef, Record, ReferenceWriter, ReportEntry, ReportKind};
use super::save::{about_what_loads, sheet_between};
use super::scene_record::{ImprintRecord, PageRecord, SceneRecord};
use super::sheet::{about, named_by};
use crate::ecs::{Imprint, Member, SerializableImprint, SerializableMember};

mod catalog;
mod claimed;
mod follow;
mod held_stamps;
mod lacking;
mod laying;
mod loops;
mod membership;
mod overrides;
mod rekey;
mod revisions;
mod siblings;
mod sources;
mod stamp_asset;
mod subtree;

pub use catalog::StampCatalog;
use claimed::Claimed;
pub use follow::{FollowOutcome, FollowRequest, PreparedFollow};
pub use held_stamps::HeldStamps;
pub(super) use lacking::{is_there, lacking, members_of, missing_among};
pub use laying::{lay_stamp, lay_stamp_at};
use loops::{hung_in, undo_moves};
pub(super) use membership::laid_in;
pub use membership::{detach_imprint, imprint_of};
pub use overrides::{apply_to_stamp, apply_to_stamp_reporting, stamp_world, ImprintOf, StampApply};
use rekey::{members, moved, moved_record, rekeyed};
pub(super) use rekey::{referring, remap_record};
pub use revisions::StampRevisions;
use siblings::{children_of, orders, restore};
pub(super) use sources::Without;
use sources::{AsFiled, ReadOnce};
pub use sources::{FrozenStamps, LaidStamps, StampLibrary};
pub use stamp_asset::StampAsset;
pub use subtree::{
    copy_subtree, instantiate_subtree, serialize_stamp, serialize_stamp_reporting,
    serialize_subtree, serialize_subtree_reporting,
};

/// The registered name of the component linking an imprint root to its stamp.
pub(super) const LINK: &str = "Imprint";

/// The registered name of the component tying a member to its imprint.
pub(super) const MEMBER: &str = "Member";

/// Where the stamps a record links to are read from.
pub trait StampSource {
    /// Returns the record of the stamp `id` as its file holds it, nested imprints collapsed.
    ///
    /// # Errors
    /// Why the stamp cannot be read.
    ///
    /// Read through a running world's [`LaidStamps`], the revision its imprints
    /// were laid from, whatever the file holds since.
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String>;

    /// Returns the record of the stamp `id` as its file stands now.
    ///
    /// Read off the frame, or by a save: it may wait for the file.
    ///
    /// # Errors
    /// Why the stamp cannot be read.
    fn stamp_now(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        self.stamp(id)
    }

    /// Returns whether the game goes without the stamp `id`, or one it holds.
    ///
    /// An imprint of such a stamp, and what hangs from it, is left out of what is read, not refused.
    fn is_left_out(&self, id: AssetUUID) -> bool {
        let _ = id;
        false
    }

    /// Takes the stamps a restored snapshot's imprints were laid from.
    ///
    /// Nothing to do for a source that holds no revision.
    fn restore(&self, stamps: Vec<(AssetUUID, SceneRecord)>) {
        let _ = stamps;
    }
}

/// A source with no stamp at all: every link is missing.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoStamps;

impl StampSource for NoStamps {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        Err(format!("no stamp source to read the stamp {id} from"))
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
        let message = format!("the stamp {id} contains itself");
        return Err(LoadFailure::of_missing(id, message));
    }
    let record = stamps.stamp(id).map_err(|error| {
        LoadFailure::of_missing(id, format!("the stamp {id} cannot be read: {error}"))
    })?;
    if record.entities.is_empty() {
        let message = format!("the stamp {id} holds no entity");
        return Err(LoadFailure::of_missing(id, message));
    }
    Ok(record)
}

/// Writes every entity as the one it holds.
struct Only(EntityRef);

impl ReferenceWriter for Only {
    fn write_entity(&mut self, _entity: EntityId) -> EntityRef {
        self.0
    }
}

fn link_to(stamp: AssetUUID) -> Record {
    let link = SerializableImprint::from(Imprint { stamp });
    to_record(&link, &mut Only(EntityRef::Outside)).unwrap_or(Record::Asset(stamp))
}

/// Returns the `Member` tying the stamp's own entity `slot` to the imprint rooted at `root`.
fn tie_to(root: PersistentId, slot: PersistentId) -> Option<Record> {
    let member = Member {
        slot,
        ..Member::default()
    };
    to_record(
        &SerializableMember::from(member),
        &mut Only(EntityRef::Id(root)),
    )
    .ok()
}

/// Returns the root a `Member` ties its entity to.
pub(super) fn tied_to(member: &Record) -> Option<PersistentId> {
    let Record::Struct { fields, .. } = member else {
        return None;
    };
    let (_, root) = fields.iter().find(|(name, _)| name == "root")?;
    named_by(root)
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
    // Over whatever the file says: only where an entity is laid tells what
    // imprint it is part of. A nested imprint wrote its own members' already.
    for slot in &record.entities {
        let components = rows.entry(map[slot]).or_default();
        components.retain(|(name, _)| name != MEMBER);
        if *slot != stamp_root {
            let tie = tie_to(root, *slot);
            components.extend(tie.map(|tie| (MEMBER.to_owned(), tie)));
        }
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
    let mut newer = Vec::new();
    // What each member an imprint moved hangs from in its stamp.
    let mut hung = HashMap::new();
    let mut stamped = Vec::with_capacity(record.imprints.len());
    for imprint in &record.imprints {
        let (base, inside) = stamp_under(imprint.stamp, imprint.root, stamps, stack)?;
        report.extend(inside);
        stamped.push((imprint, base));
    }
    let mut claimed = Claimed::of(record, &stamped);
    for (imprint, base) in stamped {
        if claimed.takes(imprint, &mut report) {
            continue;
        }
        // Read as the record linking to it declares its components: that
        // record's declarations describe every cell once expanded.
        let (base, rekinded) = super::asset_kinds::read_as(base, &record.declared);
        let (composed, left_out) = imprint.sheet.read_over(&base, &[])?;
        report.extend(rekinded);
        report.extend(left_out);
        hung.extend(hung_in(&base, &imprint.sheet));
        let mut members = rows_of(&composed);
        if !claimed.is_empty() {
            let before = rows_of(&base);
            claimed.give_way(imprint.root, &mut rows, [&before, &members], &mut report);
        }
        sources.push(base);
        // One whose sheet is newer than its stamp describes the others' cells too.
        let from = if imprint.sheet.redeclared.is_empty() {
            &mut sources
        } else {
            &mut newer
        };
        from.push(composed.clone());
        let root = members.entry(imprint.root).or_default();
        root.retain(|(name, _)| name != LINK);
        root.push((LINK.to_owned(), link_to(imprint.stamp)));
        rows.extend(members);
        laid_out.insert(imprint.root, composed.entities);
    }

    let mut entities = Vec::new();
    let mut seen = HashSet::new();
    for id in claimed.left_of(record) {
        lay(id, &mut laid_out, &mut seen, &mut entities);
    }
    for imprint in &record.imprints {
        if claimed.has(imprint.root) {
            continue;
        }
        lay(imprint.root, &mut laid_out, &mut seen, &mut entities);
    }
    undo_moves(&entities, &mut rows, &hung, &mut report);
    // Where an imprint's entities sit among others' children: the author's
    // own children of a member, a member moved under an entity of the scene.
    let placed = record.imprints.iter().map(|imprint| &imprint.sheet.orders);
    restore(&mut entities, &rows, placed.flatten());
    // The record being opened last: its declarations win, every cell saying
    // what it holds whichever its stamp was saved under.
    sources.append(&mut newer);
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
/// An imprint of a stamp the source leaves out ([`StampSource::is_left_out`]) is not in it.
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
    let (record, _) = without_gaps(record, stamps)?;
    let record = &*record;
    let stamps = &ReadOnce::new(stamps);
    let expanded = expand_in(record, stamps, &mut Stack::new());
    let (expanded, report) = expanded.map_err(|failure| {
        if failure.missing.is_empty() {
            return failure;
        }
        let linked = record.imprints.iter().map(|imprint| imprint.stamp);
        failure.lacking(missing_among(linked, stamps))
    })?;
    let report = about_what_loads(&expanded, report);
    Ok((expanded, report))
}

/// Returns where each member of the imprints `record` links to goes, their roots gone where `to` says.
///
/// A member that `known` knows goes there, with the imprint it roots, if it does.
///
/// # Errors
/// A missing stamp, or one that contains itself.
pub(super) fn members_moved(
    record: &SceneRecord,
    to: impl Fn(PersistentId) -> PersistentId,
    known: impl Fn(PersistentId) -> Option<PersistentId>,
    stamps: &dyn StampSource,
) -> Result<HashMap<PersistentId, PersistentId>, LoadFailure> {
    let stamps = ReadOnce::new(stamps);
    let mut all = HashMap::new();
    for ImprintRecord { stamp, root, .. } in &record.imprints {
        let place = (*root, to(*root));
        let mut stack = Stack::new();
        moved(*stamp, place, &known, &stamps, &mut stack, &mut all)?;
    }
    Ok(all)
}

/// Returns `record` with each outermost imprint written as a link and its differences.
///
/// A nested imprint is part of its outer imprint's differences. An imprint
/// whose stamp cannot be read is written whole, its link kept on its root:
/// [`collapse_reporting`] says which.
/// See the book: concepts/stamps.md, "When a stamp cannot be read".
///
/// # Errors
/// An imprint's differences from its stamp cannot be written.
pub fn collapse(record: &SceneRecord, stamps: &dyn StampSource) -> Result<SceneRecord, SaveError> {
    collapse_reporting(record, stamps, &[]).map(|(record, _)| record)
}

/// Does [`collapse`], and returns the imprints written whole, each on its root.
///
/// `left_out` is what the capture of `record` could not write: a member without
/// such a component did not lose it, and takes the stamp's own back.
///
/// # Errors
/// As [`collapse`].
pub fn collapse_reporting(
    record: &SceneRecord,
    stamps: &dyn StampSource,
    left_out: &[ReportEntry],
) -> Result<(SceneRecord, Vec<ReportEntry>), SaveError> {
    let ties = |page: &PageRecord| {
        let mut names = page.components.iter();
        names.any(|name| name == LINK || name == MEMBER)
    };
    if !record.pages.iter().any(ties) {
        return Ok((record.clone(), Vec::new()));
    }
    let stamps = ReadOnce::new(stamps);
    let mut rows = rows_of(record);
    untie_strangers(&mut rows);
    let position: HashMap<PersistentId, usize> = record
        .entities
        .iter()
        .enumerate()
        .map(|(at, id)| (*id, at))
        .collect();
    let mut report = Vec::new();
    let written_whole = |root: PersistentId, failure: LoadFailure| {
        let reason = failure.message;
        about(root, None, ReportKind::WrittenWhole { reason })
    };
    let mut copies: Vec<Copy> = Vec::new();
    for root in &record.entities {
        let Some(stamp) = rows.get(root).and_then(|held| link_of(held)) else {
            continue;
        };
        // Compared with the stamp as it was laid, whatever its file holds since:
        // only one whose file does not read is not linked to.
        let filed = members(stamp, *root, &AsFiled(&stamps), &mut Stack::new());
        match filed.and_then(|_| members(stamp, *root, &stamps, &mut Stack::new())) {
            Ok(members) => copies.push(Copy {
                root: *root,
                stamp,
                members: members
                    .into_iter()
                    .map(|(_, id)| id)
                    .filter(|id| position.contains_key(id))
                    .collect(),
            }),
            Err(failure) => report.push(written_whole(*root, failure)),
        }
    }
    if copies.is_empty() {
        let whole = record_from(record.entities.clone(), rows, &[record]);
        return Ok((whole, report));
    }
    // Outermost only: an imprint inside another is part of its differences.
    let nested: HashSet<PersistentId> = copies
        .iter()
        .flat_map(|copy| copy.members.iter().filter(|id| **id != copy.root))
        .copied()
        .collect();
    copies.retain(|copy| !nested.contains(&copy.root));
    // An imprint inside one written whole is a link that says itself what it is part of.
    let holders: HashSet<PersistentId> = report.iter().filter_map(|entry| entry.entity).collect();

    let scene = children_of(&record.entities, &rows);
    let mut taken: HashSet<PersistentId> = HashSet::new();
    let mut imprints = Vec::new();
    for copy in copies {
        // Expanded only to compare the imprint against: nothing is loaded
        // from it, so what reading it adapted is not reported.
        let base = match stamp_under(copy.stamp, copy.root, &stamps, &mut Stack::new()) {
            Ok((base, _)) => untied(&base),
            Err(failure) => {
                report.push(written_whole(copy.root, failure));
                continue;
            }
        };
        let mut now: HashMap<PersistentId, Vec<(String, Record)>> = copy
            .members
            .iter()
            .filter_map(|id| rows.get(id).map(|components| (*id, components.clone())))
            .collect();
        if let Some(components) = now.get_mut(&copy.root) {
            components.retain(|(name, _)| name != LINK);
        }
        for (id, components) in &mut now {
            components.retain(|(name, value)| {
                name != MEMBER
                    || (*id == copy.root
                        && tied_to(value).is_some_and(|holder| holders.contains(&holder)))
            });
        }
        let mut in_order: Vec<PersistentId> = copy.members.iter().copied().collect();
        in_order.sort_by_key(|id| position[id]);
        let now = record_from(in_order, now, &[record]);
        let mut sheet = sheet_between(&base, &now, left_out)?;
        // Of the whole scene, not of the members alone: the author's own
        // children sit among them, and they among a scene entity's.
        let stamp = children_of(&base.entities, &rows_of(&base));
        sheet.orders = orders(
            copy.root,
            &copy.members,
            &stamp,
            &scene,
            |id| parent_in(rows.get(&id)?),
            &position,
        );
        taken.extend(&copy.members);
        imprints.push(ImprintRecord {
            root: copy.root,
            stamp: copy.stamp,
            sheet,
        });
    }

    // The roots stay in the scene's order — where each imprint is laid out
    // again — and lose their rows with every other member's.
    let roots: HashSet<PersistentId> = imprints.iter().map(|imprint| imprint.root).collect();
    let entities: Vec<PersistentId> = record
        .entities
        .iter()
        .filter(|id| roots.contains(id) || !taken.contains(id))
        .copied()
        .collect();
    let plain: HashMap<PersistentId, Vec<(String, Record)>> = rows
        .into_iter()
        .filter(|(id, _)| !taken.contains(id))
        .collect();
    let mut collapsed = record_from(entities, plain, &[record]);
    collapsed.imprints = imprints;
    Ok((collapsed, report))
}

/// Takes off the `Member` of each entity tied to a root `rows` holds no imprint at.
fn untie_strangers(rows: &mut HashMap<PersistentId, Vec<(String, Record)>>) {
    let roots: HashSet<PersistentId> = rows
        .iter()
        .filter(|(_, held)| link_of(held).is_some())
        .map(|(id, _)| *id)
        .collect();
    for components in rows.values_mut() {
        components.retain(|(name, value)| {
            name != MEMBER || tied_to(value).is_some_and(|root| roots.contains(&root))
        });
    }
}

/// Returns `record` without any `Member`: laying an imprint writes them again.
fn untied(record: &SceneRecord) -> SceneRecord {
    let mut rows = rows_of(record);
    for components in rows.values_mut() {
        components.retain(|(name, _)| name != MEMBER);
    }
    record_from(record.entities.clone(), rows, &[record])
}

/// An imprint found in a record, and those of its members the record holds.
struct Copy {
    root: PersistentId,
    stamp: AssetUUID,
    members: HashSet<PersistentId>,
}

/// Returns the stamp an entity holding `components` links to, if it is an imprint's root.
fn link_of(components: &[(String, Record)]) -> Option<AssetUUID> {
    let (_, link) = components.iter().find(|(name, _)| name == LINK)?;
    linked(link)
}

#[cfg(test)]
mod tests;
