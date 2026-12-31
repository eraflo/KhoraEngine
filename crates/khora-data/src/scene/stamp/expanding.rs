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

//! Expanding the imprints of a record: each stamp laid where they stand, their sheets over it.
//!
//! See the book: concepts/stamps.md, "Identity inside an imprint".

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use super::super::apply::LoadFailure;
use super::super::asset_kinds::read_as;
use super::super::component_registration::Kept;
use super::super::record::{to_record, EntityRef, Record, ReferenceWriter, ReportEntry};
use super::super::save::as_held;
use super::super::scene_record::SceneRecord;
use super::super::DeclaredRecord;
use super::claimed::Claimed;
use super::loops::{hung_in, undo_moves};
use super::rekey::{moved, moved_record, rekeyed, remap_record};
use super::siblings::restore;
use super::{read_stamp, record_from, rows_of, Stack, StampSource, LINK, MEMBER};
use crate::ecs::{Imprint, Member, SerializableImprint, SerializableMember};

/// A stamp laid under its own root, once for all the imprints a record has of it.
struct Laid {
    stamp: AssetUUID,
    root: PersistentId,
    /// The stamp's entities, as its file holds their values.
    base: SceneRecord,
    /// What laying the imprints it holds adapted.
    inside: Vec<ReportEntry>,
    /// What reading it as the record declares its components dropped.
    rekinded: Vec<ReportEntry>,
    /// The same entities as this build reads them, and what that adapted, once asked for.
    read: Option<(SceneRecord, Vec<ReportEntry>)>,
}

impl Laid {
    /// Lays `stamp`, its components declared as `declared` says.
    ///
    /// The record linking to it describes every cell once expanded: its declarations win.
    ///
    /// # Errors
    /// The stamp, or one it holds, is missing, contains itself or cannot be read.
    fn of(
        stamp: AssetUUID,
        declared: &[DeclaredRecord],
        stamps: &dyn StampSource,
        stack: &mut Stack,
    ) -> Result<Self, LoadFailure> {
        let root = read_stamp(stamp, stamps, stack)?.entities[0];
        let (base, inside) = stamp_under(stamp, root, stamps, stack)?;
        let (base, rekinded) = read_as(base, declared);
        Ok(Self {
            stamp,
            root,
            base,
            inside,
            rekinded,
            read: None,
        })
    }

    /// Returns the stamp as the imprint rooted at `root` lays it.
    ///
    /// # Errors
    /// A stamp it holds cannot be read.
    fn at(
        &self,
        root: PersistentId,
        stamps: &dyn StampSource,
        stack: &mut Stack,
    ) -> Result<Placed, LoadFailure> {
        let mut map = HashMap::with_capacity(self.base.entities.len());
        let place = (self.root, root);
        moved(self.stamp, place, &|_| None, stamps, stack, &mut map)?;
        let base = remap_record(&self.base, &map);
        Ok(Placed { base, map })
    }

    /// Returns `placed` as this build reads it, and what that adapted.
    ///
    /// The stamp is read the first time only.
    ///
    /// # Errors
    /// The stamp cannot be read: the failure names the entity as it is in `placed`.
    fn read_at(&mut self, placed: &Placed) -> Result<(SceneRecord, Vec<ReportEntry>), LoadFailure> {
        let read =
            |record: &SceneRecord| as_held(record, record.entities.clone(), Kept::Scene, &[]);
        let (held, said) = match &mut self.read {
            Some(read) => read,
            none => {
                // Refused, it is read again as `placed` has it, for the failure to name who is there.
                let (held, said) = read(&self.base).or_else(|_| read(&placed.base))?;
                none.insert((held, said.entries))
            }
        };
        let said = self.rekinded.iter().chain(&*said);
        let said = said.map(|entry| entry.re_keyed(&placed.map)).collect();
        Ok((remap_record(held, &placed.map), said))
    }
}

/// A stamp as one imprint of it lays it, unchanged.
pub(super) struct Placed {
    pub(super) base: SceneRecord,
    /// What each entity of the stamp laid under its own root is here.
    map: HashMap<PersistentId, PersistentId>,
}

/// Returns `stamp` expanded as an unchanged imprint rooted at `root`.
///
/// The link is left off the root: it is the imprint's to carry.
pub(super) fn stamp_under(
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
            components.extend(tie.map(|tie| (MEMBER.to_owned(), tie.into())));
        }
    }
    Ok((
        record_from(expanded.entities.clone(), rows, &[&expanded]),
        report,
    ))
}

/// Returns `record` with its imprints expanded, and what the merges left out.
pub(super) fn expand_in(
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
    // Each stamp is laid and read once, whatever the number of its imprints. All are laid
    // before any is read: a missing one is told whatever the others hold.
    let mut laid: HashMap<AssetUUID, Laid> = HashMap::new();
    let mut placed = Vec::with_capacity(record.imprints.len());
    for imprint in &record.imprints {
        let stamp = match laid.entry(imprint.stamp) {
            Entry::Occupied(stamp) => stamp.into_mut(),
            Entry::Vacant(place) => {
                place.insert(Laid::of(imprint.stamp, &record.declared, stamps, stack)?)
            }
        };
        let here = stamp.at(imprint.root, stamps, stack)?;
        let inside = stamp.inside.iter();
        report.extend(inside.map(|entry| entry.re_keyed(&here.map)));
        placed.push((imprint, here));
    }
    let mut claimed = Claimed::of(record, &placed);
    for (imprint, here) in placed {
        if claimed.takes(imprint, &mut report) {
            continue;
        }
        let stamp = laid.get_mut(&imprint.stamp);
        let stamp = stamp.unwrap_or_else(|| unreachable!("each was laid above"));
        let (held, said) = stamp.read_at(&here)?;
        let base = here.base;
        let (composed, left_out) = imprint.sheet.over_held(held, said)?;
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
        root.push((LINK.to_owned(), link_to(imprint.stamp).into()));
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
    let orders = record.imprints.iter().map(|imprint| &imprint.sheet.orders);
    restore(&mut entities, &rows, orders.flatten());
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
