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

//! Sheets, taken between records of real worlds and laid over records of others.

mod checks;
mod damaged;
mod declared;
mod digest;
mod entities;
mod fixtures;
pub(in crate::scene) mod laws;
mod leaves;
pub(in crate::scene) mod lists;
mod loops;
mod lost_work;
mod odd_values;
mod orders;
mod rules;

use std::collections::{BTreeMap, HashMap, HashSet};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use super::{Sheet, TraitColumn};
use crate::ecs::{Component, ComponentBundle, World};
use crate::scene::entity_refs::parent_in;
use crate::scene::record::{same, Record, ReportEntry, ReportKind};
use crate::scene::{apply, capture_world, Identity, SceneRecord};

/// The identity of the entity a test calls `n`.
pub(in crate::scene) fn id(n: u64) -> PersistentId {
    PersistentId::authored(n)
}

/// Spawns the entity `n` holding `bundle`.
pub(in crate::scene) fn place(world: &mut World, n: u64, bundle: impl ComponentBundle) -> EntityId {
    let entity = world.spawn(bundle);
    world.set_persistent_id(entity, id(n));
    entity
}

/// The entity `n` of `world`.
pub(in crate::scene) fn at(world: &World, n: u64) -> EntityId {
    world
        .entity_with_id(id(n))
        .unwrap_or_else(|| panic!("no entity {n}"))
}

/// The record of a world `build` fills.
pub(in crate::scene) fn level(build: impl FnOnce(&mut World)) -> SceneRecord {
    let mut world = World::new();
    build(&mut world);
    capture_world(&world).expect("the world captures")
}

/// `record` loaded into a world of its own.
pub(in crate::scene) fn opened(record: &SceneRecord) -> World {
    let mut world = World::new();
    apply(&mut world, record, Identity::Keep).expect("the record loads");
    world
}

/// The record of `record`'s world once `edit` changed it.
pub(in crate::scene) fn edited(record: &SceneRecord, edit: impl FnOnce(&mut World)) -> SceneRecord {
    let mut world = opened(record);
    edit(&mut world);
    capture_world(&world).expect("the world captures")
}

/// `record` with the component `T` of entity `n` changed by `edit`.
fn with<T: Component>(record: &SceneRecord, n: u64, edit: impl FnOnce(&mut T)) -> SceneRecord {
    edited(record, |world| {
        let entity = at(world, n);
        let mut value = world.clone_component::<T>(entity).expect("it holds one");
        edit(&mut value);
        assert!(world.set_component(entity, value));
    })
}

/// What `now` changed of `below`, laid over `today`.
fn laid(
    below: &SceneRecord,
    now: &SceneRecord,
    today: &SceneRecord,
) -> (SceneRecord, Vec<ReportEntry>) {
    Sheet::between(below, now).over(today)
}

/// The component `T` of entity `n` once `record` is loaded, `None` when it holds none.
fn value<T: Component>(record: &SceneRecord, n: u64) -> Option<T> {
    let world = opened(record);
    world.clone_component::<T>(at(&world, n))
}

/// The components of `entity` in `record`, by name.
fn components(record: &SceneRecord, entity: PersistentId) -> BTreeMap<&str, &Record> {
    let mut found = BTreeMap::new();
    for page in &record.pages {
        for row in (0..page.rows.len()).filter(|row| page.rows[*row] == entity) {
            for (name, column) in page.components.iter().zip(&page.columns) {
                let twice = found.insert(name.as_str(), &*column[row]);
                assert!(twice.is_none(), "{entity:?} holds two `{name}`");
            }
        }
    }
    found
}

/// The parent of `entity` in `record`; `None` for a root and one whose parent it does not hold.
fn parent(record: &SceneRecord, entity: PersistentId) -> Option<PersistentId> {
    let held = components(record, entity).remove("Parent")?.clone();
    parent_in(&[("Parent".to_owned(), held.into())])
        .filter(|parent| record.entities.contains(parent))
}

/// The children of each parent of `record` in its order, the roots under `None`.
pub(in crate::scene) fn children(
    record: &SceneRecord,
) -> HashMap<Option<PersistentId>, Vec<PersistentId>> {
    let mut children: HashMap<_, Vec<_>> = HashMap::new();
    for entity in &record.entities {
        let under = parent(record, *entity);
        children.entry(under).or_default().push(*entity);
    }
    children
}

/// The entities `children` holds, listed as a capture lists them: the roots, then breadth first.
pub(in crate::scene) fn listed(
    children: &HashMap<Option<PersistentId>, Vec<PersistentId>>,
) -> Vec<PersistentId> {
    let mut entities = children.get(&None).cloned().unwrap_or_default();
    let mut next = 0;
    while next < entities.len() {
        if let Some(under) = children.get(&Some(entities[next])) {
            entities.extend(under);
        }
        next += 1;
    }
    entities
}

/// `record` with the children of `under` in the order `ordered` gives.
pub(in crate::scene) fn ordered(
    record: &SceneRecord,
    under: Option<u64>,
    ordered: &[u64],
) -> SceneRecord {
    let mut children = children(record);
    let ordered: Vec<PersistentId> = ordered.iter().map(|n| id(*n)).collect();
    let former = children.insert(under.map(id), ordered.clone());
    let set = |ids: &[PersistentId]| ids.iter().copied().collect::<HashSet<_>>();
    assert_eq!(
        set(&former.unwrap_or_default()),
        set(&ordered),
        "the same children"
    );
    SceneRecord {
        entities: listed(&children),
        ..record.clone()
    }
}

/// The children of `under` in `record`, by the numbers the tests give them.
pub(in crate::scene) fn order_under(record: &SceneRecord, under: Option<u64>) -> Vec<u64> {
    children(record)
        .remove(&under.map(id))
        .unwrap_or_default()
        .into_iter()
        .map(PersistentId::to_bits)
        .collect()
}

/// Says how two records differ as worlds, `None` when they hold the same one.
///
/// Compares the entities in order and each one's components by name, floats by
/// their bits; never the order of the pages.
fn difference(a: &SceneRecord, b: &SceneRecord) -> Option<String> {
    if a.entities != b.entities {
        return Some(format!("entities {:?} / {:?}", a.entities, b.entities));
    }
    if a.declared != b.declared {
        return Some(format!("declared {:?} / {:?}", a.declared, b.declared));
    }
    a.entities.iter().find_map(|entity| {
        let (of_a, of_b) = (components(a, *entity), components(b, *entity));
        if !of_a.keys().eq(of_b.keys()) {
            let names = (of_a.keys(), of_b.keys());
            return Some(format!("{entity:?} holds {names:?}"));
        }
        of_a.iter()
            .find(|(name, held)| !same(held, of_b[*name]))
            .map(|(name, held)| format!("{entity:?} `{name}`: {held:?} / {:?}", of_b[name]))
    })
}

/// Asserts two records hold the same world.
#[track_caller]
pub(in crate::scene) fn assert_same_world(a: &SceneRecord, b: &SceneRecord) {
    if let Some(difference) = difference(a, b) {
        panic!("the two worlds differ: {difference}");
    }
}

/// What a report says of entity `n`, `component` and `path` empty for the whole of either.
pub(in crate::scene) fn entry(
    n: u64,
    component: &str,
    path: &str,
    kind: ReportKind,
) -> ReportEntry {
    ReportEntry {
        entity: Some(id(n)),
        component: (!component.is_empty()).then(|| component.to_owned()),
        path: path.to_owned(),
        kind,
    }
}

/// The only column of `sheet`, holding a single row.
#[track_caller]
fn only_trait(sheet: &Sheet) -> &TraitColumn {
    let [column] = sheet.traits.as_slice() else {
        panic!("one column, not {:?}", sheet.traits);
    };
    assert_eq!(column.rows.len(), 1, "{column:?}");
    assert_eq!(column.below.len(), 1, "{column:?}");
    assert_eq!(column.values.len(), 1, "{column:?}");
    column
}

/// `record` without the newtypes around it.
fn bare(record: &Record) -> &Record {
    match record {
        Record::Newtype { value, .. } => bare(value),
        other => other,
    }
}

/// The value at the dotted `path` of a component, newtypes looked through.
fn inside<'r>(record: &'r Record, path: &str) -> &'r Record {
    if path.is_empty() {
        return record;
    }
    let record = bare(record);
    let (step, rest) = path.split_once('.').unwrap_or((path, ""));
    let Record::Struct { fields, .. } = record else {
        panic!("no `{step}` in {record:?}");
    };
    let (_, value) = fields
        .iter()
        .find(|(name, _)| name == step)
        .unwrap_or_else(|| panic!("no `{step}` in {record:?}"));
    inside(value, rest)
}
