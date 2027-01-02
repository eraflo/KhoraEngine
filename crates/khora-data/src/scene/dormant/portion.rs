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

//! A part of what a save says, taken out of it and put back.

use std::collections::{BTreeMap, HashSet};

use khora_core::ecs::PersistentId;

use crate::scene::declared::{described, DeclaredRecord};
use crate::scene::load::pages::OwnedComponents;
use crate::scene::load::pages::{component, components_of, owned, Pages};
use crate::scene::sheet::{named_by, Redeclared, RemovedComponents, Sheet, TraitColumn, PARENT};
use crate::scene::zone::joined;
use crate::scene::{SaveRecord, SceneRecord};

/// What a save says of some entities, by whom it is given to.
pub(in crate::scene) type Portions = BTreeMap<PersistentId, SaveRecord>;

/// Takes out of `save` all it says of the entities `owner` gives to someone, but the order of
/// children.
///
/// What it says of an entity is its values, what was put on it and taken off, its death, itself
/// when the save makes it, and its imprint and outline when it is the root of one.
pub(in crate::scene) fn taken_out(
    save: &mut SaveRecord,
    owner: impl Fn(PersistentId) -> Option<PersistentId>,
) -> Portions {
    let mut portions = Portions::new();
    let sheet = &mut save.sheet;
    for (to, part) in split(&mut sheet.drawn, &owner) {
        portions.entry(to).or_default().sheet.drawn = part;
    }
    for (to, part) in split(&mut sheet.added, &owner) {
        portions.entry(to).or_default().sheet.added = part;
    }
    for (to, part) in split(&mut sheet.witnesses, &owner) {
        portions.entry(to).or_default().sheet.witnesses = part;
    }
    for column in &mut sheet.traits {
        for (to, part) in split_column(column, &owner) {
            portions.entry(to).or_default().sheet.traits.push(part);
        }
    }
    sheet.traits.retain(|column| !column.rows.is_empty());
    sheet.removed.retain_mut(|removed| {
        let Some(to) = owner(removed.entity) else {
            return true;
        };
        let taken = RemovedComponents {
            entity: removed.entity,
            components: std::mem::take(&mut removed.components),
        };
        portions.entry(to).or_default().sheet.removed.push(taken);
        false
    });
    sheet.erased.retain(|id| {
        let to = owner(*id);
        if let Some(to) = to {
            portions.entry(to).or_default().sheet.erased.push(*id);
        }
        to.is_none()
    });
    let imprints = std::mem::take(&mut save.imprints);
    for imprint in imprints {
        match owner(imprint.root) {
            Some(to) => portions.entry(to).or_default().imprints.push(imprint),
            None => save.imprints.push(imprint),
        }
    }
    let outlines = std::mem::take(&mut save.outlines);
    for outline in outlines {
        match owner(outline.root) {
            Some(to) => portions.entry(to).or_default().outlines.push(outline),
            None => save.outlines.push(outline),
        }
    }
    for portion in portions.values_mut() {
        declare(&mut portion.sheet, &save.sheet);
    }
    portions
}

/// Puts `portion` back into `save`, laid before what `save` says of the order of children.
///
/// What both put on one entity of the level is put on it once.
pub(in crate::scene) fn put_back(save: &mut SaveRecord, portion: SaveRecord) {
    let (sheet, mut part) = (&mut save.sheet, portion.sheet);
    for (whole, part) in [
        (&mut sheet.added, &mut part.added),
        (&mut sheet.witnesses, &mut part.witnesses),
    ] {
        let known: HashSet<PersistentId> = whole.entities.iter().copied().collect();
        let both = split(part, &|id| known.contains(&id).then_some(id));
        for (id, part) in both {
            let held = components_of(&part);
            give(whole, id, held.get(&id).map(owned).unwrap_or_default());
        }
    }
    for (whole, part) in [
        (&mut sheet.drawn, part.drawn),
        (&mut sheet.added, part.added),
        (&mut sheet.witnesses, part.witnesses),
    ] {
        if !part.entities.is_empty() {
            *whole = joined(vec![std::mem::take(whole), part]);
        }
    }
    for column in part.traits {
        let same = sheet.traits.iter_mut().find(|one| {
            let is_same = one.component == column.component && one.path == column.path;
            is_same && one.was.is_empty() == column.was.is_empty()
        });
        match same {
            None => sheet.traits.push(column),
            Some(same) => {
                same.rows.extend(column.rows);
                same.below.extend(column.below);
                same.values.extend(column.values);
                same.was.extend(column.was);
            }
        }
    }
    sheet.removed.extend(part.removed);
    sheet.erased.extend(part.erased);
    sheet.orders.splice(0..0, part.orders);
    save.imprints.extend(portion.imprints);
    save.outlines.extend(portion.outlines);
    let is_new = |one: &DeclaredRecord| !sheet.declared.iter().any(|known| known.name == one.name);
    let declared: Vec<_> = part.declared.into_iter().filter(is_new).collect();
    sheet.declared.extend(declared);
    sheet.declared.sort_by(|a, b| a.name.cmp(&b.name));
    let is_new = |one: &Redeclared| {
        let mut known = sheet.redeclared.iter();
        !known.any(|known| known.component == one.component)
    };
    let redeclared: Vec<_> = part.redeclared.into_iter().filter(is_new).collect();
    sheet.redeclared.extend(redeclared);
    sheet
        .redeclared
        .sort_by(|a, b| a.component.cmp(&b.component));
}

/// Returns whom `sheet` says `id` hangs from, `Some(None)` for no one; `None` when it does not say.
pub(in crate::scene) fn parent_told(
    sheet: &Sheet,
    id: PersistentId,
) -> Option<Option<PersistentId>> {
    let mut parents = sheet.parents();
    let mut removed = sheet.removed.iter();
    let drawn = components_of(&sheet.drawn);
    let drawn = drawn.get(&id).and_then(|held| component(held, PARENT));
    let is_let_go = |one: &RemovedComponents| {
        one.entity == id && one.components.iter().any(|name| name == PARENT)
    };
    let hung = parents
        .find(|(one, _)| *one == id)
        .map(|(_, parent)| parent);
    match hung.or_else(|| named_by(drawn?)) {
        Some(parent) => Some(Some(parent)),
        None => removed.any(is_let_go).then_some(None),
    }
}

/// Has `sheet` say nothing of the components `is_kept` refuses.
pub(in crate::scene) fn retain(sheet: &mut Sheet, is_kept: impl Fn(PersistentId, &str) -> bool) {
    for column in &mut sheet.traits {
        let name = column.component.clone();
        split_column(column, &|id| (!is_kept(id, &name)).then_some(id));
    }
    sheet.traits.retain(|column| !column.rows.is_empty());
    for removed in &mut sheet.removed {
        let entity = removed.entity;
        removed.components.retain(|name| is_kept(entity, name));
    }
    let is_empty = |removed: &RemovedComponents| removed.components.is_empty();
    sheet.removed.retain(|removed| !is_empty(removed));
    for record in [&mut sheet.drawn, &mut sheet.added, &mut sheet.witnesses] {
        let held = components_of(record);
        let names = |id: &PersistentId| held.get(id).into_iter().flatten();
        let mut entities = record.entities.iter();
        if entities.all(|id| names(id).all(|(name, _)| is_kept(*id, name))) {
            continue;
        }
        let entities = record.entities.clone();
        let mut pages = Pages::default();
        for id in &entities {
            let mut components = held.get(id).map(owned).unwrap_or_default();
            components.retain(|(name, _)| is_kept(*id, name));
            pages.push(*id, components);
        }
        *record = SceneRecord {
            entities,
            declared: described(&pages.pages, &record.declared),
            pages: pages.pages,
            imprints: Vec::new(),
        };
    }
    // One made is listed though it holds nothing; one nothing is put on is not.
    for record in [&mut sheet.added, &mut sheet.witnesses] {
        let given = record.pages.iter().flat_map(|page| &page.rows);
        let given: HashSet<PersistentId> = given.copied().collect();
        record.entities.retain(|id| given.contains(id));
    }
}

/// Has `sheet` say nothing of whom `id` hangs from.
pub(in crate::scene) fn forget_the_parent(sheet: &mut Sheet, id: PersistentId) {
    retain(sheet, |one, name| one != id || name != PARENT);
}

/// Has `record` hold `components` for `id`, listed last when it was not.
pub(in crate::scene) fn give(
    record: &mut SceneRecord,
    id: PersistentId,
    components: OwnedComponents,
) {
    let mut held = components_of(record);
    let mut given = held
        .remove(&id)
        .map(|held| owned(&held))
        .unwrap_or_default();
    given.extend(components);
    let mut entities = record.entities.clone();
    if !entities.contains(&id) {
        entities.push(id);
    }
    let mut pages = Pages::default();
    for entity in &entities {
        let components = match *entity == id {
            true => std::mem::take(&mut given),
            false => held.get(entity).map(owned).unwrap_or_default(),
        };
        pages.push(*entity, components);
    }
    *record = SceneRecord {
        entities,
        declared: described(&pages.pages, &record.declared),
        pages: pages.pages,
        imprints: Vec::new(),
    };
}

/// Takes out of `record` the entities `owner` gives to someone, with what they hold.
fn split(
    record: &mut SceneRecord,
    owner: &impl Fn(PersistentId) -> Option<PersistentId>,
) -> BTreeMap<PersistentId, SceneRecord> {
    let owners: Vec<_> = record.entities.iter().map(|id| owner(*id)).collect();
    if owners.iter().all(Option::is_none) {
        return BTreeMap::new();
    }
    let held = components_of(record);
    let mut parts: BTreeMap<Option<PersistentId>, (Vec<PersistentId>, Pages)> = BTreeMap::new();
    for (id, to) in record.entities.iter().zip(owners) {
        let (entities, pages) = parts.entry(to).or_default();
        entities.push(*id);
        pages.push(*id, held.get(id).map(owned).unwrap_or_default());
    }
    let parts = parts.into_iter().map(|(to, (entities, pages))| {
        let part = SceneRecord {
            entities,
            declared: described(&pages.pages, &record.declared),
            pages: pages.pages,
            imprints: Vec::new(),
        };
        (to, part)
    });
    let mut parts: BTreeMap<_, _> = parts.collect();
    *record = parts.remove(&None).unwrap_or_default();
    let given = parts.into_iter();
    given.filter_map(|(to, part)| Some((to?, part))).collect()
}

/// Takes out of `column` the rows `owner` gives to someone.
fn split_column(
    column: &mut TraitColumn,
    owner: &impl Fn(PersistentId) -> Option<PersistentId>,
) -> BTreeMap<PersistentId, TraitColumn> {
    let owners: Vec<_> = column.rows.iter().map(|id| owner(*id)).collect();
    if owners.iter().all(Option::is_none) {
        return BTreeMap::new();
    }
    let empty = TraitColumn {
        component: column.component.clone(),
        path: column.path.clone(),
        ..TraitColumn::default()
    };
    let whole = std::mem::replace(column, empty.clone());
    let mut parts: BTreeMap<PersistentId, TraitColumn> = BTreeMap::new();
    let mut was = whole.was.into_iter();
    let rows = whole.rows.into_iter().zip(whole.below).zip(whole.values);
    for (((id, digest), value), to) in rows.zip(owners) {
        let into = match to {
            None => &mut *column,
            Some(to) => parts.entry(to).or_insert_with(|| empty.clone()),
        };
        into.rows.push(id);
        into.below.push(digest);
        into.values.push(value);
        into.was.extend(was.next());
    }
    parts
}

/// Has `portion` declare, as `sheet` does, the components it holds.
fn declare(portion: &mut Sheet, sheet: &Sheet) {
    if sheet.declared.is_empty() && sheet.redeclared.is_empty() {
        return;
    }
    let records = [&portion.drawn, &portion.added, &portion.witnesses];
    let pages = records.into_iter().flat_map(|record| &record.pages);
    let names = pages.flat_map(|page| &page.components);
    let names = names.chain(portion.traits.iter().map(|column| &column.component));
    let names: HashSet<String> = names.cloned().collect();
    let declared = sheet.declared.iter();
    portion.declared = declared
        .filter(|one| names.contains(&one.name))
        .cloned()
        .collect();
    let redeclared = sheet.redeclared.iter();
    portion.redeclared = redeclared
        .filter(|one| names.contains(&one.component))
        .cloned()
        .collect();
}
