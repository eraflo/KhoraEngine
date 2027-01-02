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

//! Putting to sleep what a save says of those that depend on what is missing.

use std::collections::{HashMap, HashSet};

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ZoneId};

use super::hierarchy::{why, Hierarchy};
use super::portion::{forget_the_parent, taken_out};
use super::{keeper_of, Needs, DORMANT};
use crate::ecs::{Dormant, SerializableDormant, SerializableTraveller, Traveller};
use crate::scene::declared::described;
use crate::scene::entity_refs::named_in;
use crate::scene::load::pages::OwnedComponents;
use crate::scene::load::pages::{component, components_of, owned, Components, Pages};
use crate::scene::record::SharedRecord;
use crate::scene::record::{to_record, EntityRef, ReferenceWriter, ReportEntry, ReportKind};
use crate::scene::sheet::{about, parent_to, ChildOrder, RemovedComponents, Sheet, PARENT};
use crate::scene::zone::TRAVELLER;
use crate::scene::{
    CompactEncoding, LoadFailure, SaveRecord, SceneEncoding, SceneRecord, StampSource,
};

/// Returns `save`, that of `place`, those that depend on a stamp left out of `stamps` asleep,
/// and tells each.
///
/// `below` is what the level of the place holds, read without the stamps of `gaps`: all the save
/// says of someone it does not have is kept by the keeper of the place.
///
/// # Errors
///
/// A stamp the game does not go without cannot be read.
pub(in crate::scene) fn lull(
    mut save: SaveRecord,
    place: Option<ZoneId>,
    (below, gaps): (&SceneRecord, &[AssetUUID]),
    stamps: &dyn StampSource,
) -> Result<(SaveRecord, Vec<ReportEntry>), LoadFailure> {
    let mut imprints = save.imprints.iter();
    if gaps.is_empty() && !imprints.any(|imprint| stamps.is_left_out(imprint.stamp)) {
        return Ok((save, Vec::new()));
    }
    let mut hierarchy = Hierarchy::default();
    hierarchy.note_parents(below);
    hierarchy.note_moves(&save.sheet, |_| true);
    hierarchy.note_parents(&save.sheet.drawn);
    hierarchy.note_made(&save, stamps)?;

    let made = save.sheet.drawn.entities.clone();
    let erased: HashSet<PersistentId> = save.sheet.erased.iter().copied().collect();
    let left = below.entities.iter().filter(|id| !erased.contains(id));
    let entities: Vec<PersistentId> = left.chain(&made).copied().collect();
    let listed: HashSet<PersistentId> = below.entities.iter().chain(&made).copied().collect();
    let mut missing = hierarchy.needs();
    missing.extend(gaps);
    let asleep = hierarchy.beneath(&entities, &listed, hierarchy.lacking(), &missing);

    let is_known = |id: &PersistentId| listed.contains(id) || hierarchy.root_of(*id).is_some();
    let keeper = keeper_of(place);
    let mut portions = taken_out(&mut save, |id| {
        let one = hierarchy.root_of(id).unwrap_or(id);
        match asleep.contains_key(&one) {
            true => Some(one),
            false => (!is_known(&id)).then_some(keeper),
        }
    });

    let is_there = |id: PersistentId| {
        let root = hierarchy.root_of(id);
        listed.contains(&id) || root.is_some_and(|root| !asleep.contains_key(&root))
    };
    let is_told = |order: &&ChildOrder| !those_in(order).all(is_there);
    let orders: Vec<ChildOrder> = save.sheet.orders.iter().filter(is_told).cloned().collect();
    for order in orders {
        // Of a place that keeps something, it stays there; else it goes with one it is about.
        let one = those_in(&order).find(|id| gaps.is_empty() && asleep.contains_key(id));
        let portion = portions.entry(one.unwrap_or(keeper)).or_default();
        portion.sheet.orders.push(order);
    }

    let held = components_of(below);
    let mut report = Vec::new();
    let mut bare: HashMap<PersistentId, OwnedComponents> = HashMap::new();
    for id in entities.iter().filter(|id| asleep.contains_key(id)) {
        let needs = &asleep[id];
        let mut portion = portions.remove(id).unwrap_or_default();
        let is_alive = |id: PersistentId| listed.contains(&id) && !erased.contains(&id);
        let mut parent = hierarchy.parent(*id);
        let root = parent.and_then(|parent| hierarchy.root_of(parent));
        if parent.is_some_and(|parent| is_alive(parent) || is_there(parent)) {
            forget_the_parent(own_sheet(&mut portion), *id);
        } else {
            // From a part that is not there: from its root meanwhile, and it goes where that goes.
            parent = root.filter(|root| is_alive(*root));
        }
        let mut components = vec![dormant(*id, place, needs, &portion)?];
        components.extend(traveller_of(*id, &portion, &held));
        let parent = parent.and_then(parent_to);
        components.extend(parent.map(|parent| (PARENT.to_owned(), parent)));
        bare.insert(*id, components);
        let reason = why(needs);
        report.push(about(*id, None, ReportKind::NotLoaded { reason }));
    }

    let portion = portions.remove(&keeper).unwrap_or_default();
    let mut made = made;
    if !gaps.is_empty() || portion != SaveRecord::default() {
        bare.insert(keeper, vec![dormant(keeper, place, &missing, &portion)?]);
        made.push(keeper);
        for gap in gaps {
            let reason = why(&Needs::from([*gap]));
            report.push(about(keeper, None, ReportKind::NotLoaded { reason }));
        }
    }

    let is_made: HashSet<PersistentId> = made.iter().copied().collect();
    let of_level = below.entities.iter();
    let of_level = of_level.filter(|id| bare.contains_key(id) && !is_made.contains(id));
    let of_level: Vec<PersistentId> = of_level.copied().collect();
    for id in &of_level {
        let names = held.get(id).into_iter().flatten();
        let components: Vec<String> = names.map(|(name, _)| (*name).to_owned()).collect();
        if !components.is_empty() {
            let entity = *id;
            let removed = RemovedComponents { entity, components };
            save.sheet.removed.push(removed);
        }
    }
    save.sheet.drawn = holding(&save.sheet.drawn, made, &mut bare);
    let mut added = save.sheet.added.entities.clone();
    added.extend(of_level);
    save.sheet.added = holding(&save.sheet.added, added, &mut bare);
    Ok((save, report))
}

/// Returns what `id`, of which the save says `portion` and its level what `held` has, travels
/// under, if it does.
///
/// It is let off a place left asleep as it would be awake.
fn traveller_of(
    id: PersistentId,
    portion: &SaveRecord,
    held: &HashMap<PersistentId, Components<'_>>,
) -> Option<(String, SharedRecord)> {
    let mut outlines = portion.outlines.iter();
    let named = outlines.find_map(|outline| outline.traveller.clone());
    let value = named.and_then(|name| {
        let traveller = SerializableTraveller::from(Traveller { name });
        to_record(&traveller, &mut Listed(&[]))
            .ok()
            .map(SharedRecord::from)
    });
    let given = [&portion.sheet.drawn, &portion.sheet.added].map(components_of);
    let given = given.iter().chain([held]);
    let mut given = given.filter_map(|held| component(held.get(&id)?, TRAVELLER));
    let mut removed = portion.sheet.removed.iter().flat_map(|one| &one.components);
    if removed.any(|name| name == TRAVELLER) {
        return None;
    }
    let value = value.or_else(|| given.next().cloned())?;
    Some((TRAVELLER.to_owned(), value))
}

/// Returns whom `order` names: the parent, those it places, and those they are placed beside.
fn those_in(order: &ChildOrder) -> impl Iterator<Item = PersistentId> + '_ {
    let beside = order.placed.iter();
    let beside = beside.flat_map(|placed| placed.after.into_iter().chain(placed.before));
    let placed = order.placed.iter().map(|placed| placed.child);
    order.parent.into_iter().chain(placed).chain(beside)
}

/// Returns the sheet of `portion`, all of one entity, that says whom it hangs from: that of its
/// imprint when it is the root of one.
pub(super) fn own_sheet(portion: &mut SaveRecord) -> &mut Sheet {
    match portion.imprints.first_mut() {
        Some(imprint) => &mut imprint.sheet,
        None => &mut portion.sheet,
    }
}

/// Writes each entity as the one of its place in the list.
struct Listed<'n>(&'n [PersistentId]);

impl ReferenceWriter for Listed<'_> {
    fn write_entity(&mut self, entity: EntityId) -> EntityRef {
        let named = self.0.get(entity.index as usize);
        named.map_or(EntityRef::Outside, |id| EntityRef::Id(*id))
    }
}

/// Returns the component `id` sleeps by in `place`, keeping `portion`.
fn dormant(
    id: PersistentId,
    place: Option<ZoneId>,
    needs: &Needs,
    portion: &SaveRecord,
) -> Result<(String, SharedRecord), LoadFailure> {
    let sheets = portion.imprints.iter().map(|imprint| &imprint.sheet);
    let sheets = sheets.chain([&portion.sheet]);
    let named: HashSet<PersistentId> = sheets.flat_map(named_in).collect();
    let mut named: Vec<PersistentId> = named.into_iter().filter(|one| *one != id).collect();
    named.sort_unstable();
    let kept = CompactEncoding.encode_save(portion);
    let kept = kept.map_err(|error| LoadFailure::new(error.0))?;
    let places = (0..named.len() as u32).map(|index| EntityId {
        index,
        generation: 0,
    });
    let dormant = Dormant {
        needs: needs.iter().copied().collect(),
        names: places.collect(),
        place,
        kept,
    };
    let written = to_record(&SerializableDormant::from(dormant), &mut Listed(&named));
    let written = written.map_err(|error| LoadFailure::new(error.to_string()))?;
    Ok((DORMANT.to_owned(), written.into()))
}

/// Returns `entities`, each holding what `bare` has for it, else what `record` does.
fn holding(
    record: &SceneRecord,
    entities: Vec<PersistentId>,
    bare: &mut HashMap<PersistentId, OwnedComponents>,
) -> SceneRecord {
    let held = components_of(record);
    let mut pages = Pages::default();
    for id in &entities {
        let components = bare.remove(id);
        let components = components.or_else(|| Some(owned(held.get(id)?)));
        pages.push(*id, components.unwrap_or_default());
    }
    SceneRecord {
        entities,
        declared: described(&pages.pages, &record.declared),
        pages: pages.pages,
        imprints: Vec::new(),
    }
}
