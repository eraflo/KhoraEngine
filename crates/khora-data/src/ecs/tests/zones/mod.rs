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

//! The zones of a world: whose each entity is, the pages that keep their rows, and a zone
//! taken out of the world and put back.

mod asleep;
mod detached_worlds;
mod entities_made;
mod going_back;
mod held_ids;
mod hierarchy;
mod identities;
mod layouts;
mod leaving;
mod moves_cut_short;
mod pages;
mod panicking_values;
mod random_directories;
mod random_play;
mod regrouping;
mod shrunk_pages;
mod taken_out;
mod travellers;

use std::collections::{BTreeMap, HashMap, HashSet};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::script::ScriptValue;

use super::photo::{components_of, empty_world, note_of, Cast};
use super::{NonCopyableComponent, Position, RenderId, RenderTag, SoaSpeed, Velocity};
use crate::ecs::pages::page_group::PageGroup;
use crate::ecs::{
    ComponentKey, DetachedZone, EcsMaintenance, Name, Parent, SemanticDomain, Transform, World,
};
use crate::tests::zone::zone;

/// What one entity is: its identity, its zone and the value of each component it holds.
type Being = (PersistentId, Option<ZoneId>, BTreeMap<String, String>);

/// All a world holds and says of its entities, whatever pages their rows are on.
#[derive(Debug, Clone, PartialEq)]
struct Seen {
    /// Every live entity, by its index and its generation.
    beings: BTreeMap<(u32, u32), Being>,
    /// Who a query over two domains yields, with its values, in the order of the entities.
    queried: Vec<((u32, u32), i32, Option<i32>)>,
    /// Who holds a marker, by the marker's own query.
    tagged: Vec<(u32, u32)>,
}

/// Returns what tells `entity` from any other, in order.
fn number(entity: EntityId) -> (u32, u32) {
    (entity.index, entity.generation)
}

impl Seen {
    /// Reads `world` whole, giving an identity to each entity without one.
    #[track_caller]
    fn of(world: &World) -> Self {
        let mut beings = BTreeMap::new();
        for entity in world.iter_entities() {
            let id = world.persistent_id(entity).expect("alive");
            assert_eq!(world.entity_with_id(id), Some(entity), "known by {id:?}");
            let mut held = components_of(world, entity);
            if let Some(name) = world.get::<Name>(entity) {
                let place = world.get::<Transform>(entity);
                held.insert("Name".to_owned(), format!("{name:?} at {place:?}"));
            }
            beings.insert(number(entity), (id, world.zone_of(entity), held));
        }
        assert_eq!(world.entity_count(), beings.len(), "the entities counted");
        let queried = world.query::<(EntityId, &Position, Option<&RenderId>)>();
        let mut queried: Vec<_> = queried
            .map(|(entity, place, render)| (number(entity), place.0, render.map(|id| id.0)))
            .collect();
        queried.sort_unstable();
        let tagged = world.query::<(EntityId, &RenderTag)>();
        let mut tagged: Vec<_> = tagged.map(|(entity, _)| number(entity)).collect();
        tagged.sort_unstable();
        Self {
            beings,
            queried,
            tagged,
        }
    }

    /// Returns this without the entities of `gone`.
    fn without(mut self, gone: &[EntityId]) -> Self {
        let gone: HashSet<(u32, u32)> = gone.iter().copied().map(number).collect();
        self.beings.retain(|entity, _| !gone.contains(entity));
        self.queried.retain(|(entity, _, _)| !gone.contains(entity));
        self.tagged.retain(|entity| !gone.contains(entity));
        self
    }

    /// Returns this without what is not of `zone`.
    fn of_zone(self, zone: ZoneId) -> Self {
        let others: Vec<EntityId> = (self.beings.iter())
            .filter(|(_, (_, of, _))| *of != Some(zone))
            .map(|(&(index, generation), _)| EntityId { index, generation })
            .collect();
        self.without(&others)
    }
}

/// Fails unless each child is of its parent's zone, and the zones are counted as they are.
#[track_caller]
fn assert_zones_agree(world: &World, context: &str) {
    let mut counted: BTreeMap<ZoneId, usize> = BTreeMap::new();
    for entity in world.iter_entities() {
        let zone = world.zone_of(entity);
        if let Some(zone) = zone {
            *counted.entry(zone).or_default() += 1;
        }
        let parent = world.get::<Parent>(entity).map(|parent| parent.0);
        if let Some(parent) = parent.filter(|parent| world.contains(*parent)) {
            let above = world.zone_of(parent);
            assert_eq!(zone, above, "{context}: {entity:?}, under {parent:?}");
        }
    }
    let zones: Vec<(ZoneId, usize)> = world.zones().collect();
    let counted: Vec<(ZoneId, usize)> = counted.into_iter().collect();
    assert_eq!(zones, counted, "{context}: the zones counted");
}

/// The live rows of each page that has any, by its page id.
pub(super) fn live_rows(world: &World) -> BTreeMap<u32, Vec<EntityId>> {
    let mut rows = BTreeMap::new();
    for (id, page) in world.storage.pages.iter().enumerate() {
        let live = page.entities.iter().enumerate();
        let live = live.filter(|(row, entity)| world.is_live_row(**entity, id as u32, *row));
        let live: Vec<EntityId> = live.map(|(_, entity)| *entity).collect();
        if !live.is_empty() {
            rows.insert(id as u32, live);
        }
    }
    rows
}

/// Fails unless each live row is on a page that may hold its entity's zone, no two pages
/// stand for the same rows, and each domain knows who has a row in it.
#[track_caller]
pub(super) fn assert_pages_keep_their_zones(world: &World, context: &str) {
    let mut kept = HashMap::new();
    let mut placed: HashSet<(usize, u32)> = HashSet::new();
    for (id, live) in live_rows(world) {
        let page = &world.storage.pages[id as usize];
        let group = world.page_group(id);
        placed.extend(
            live.iter()
                .map(|entity| (page.domain.index(), entity.index)),
        );
        let other = kept.insert((page.domain, page.keys.clone(), group), id);
        assert_eq!(other, None, "{context}: {group:?} has page {id} too");
        for entity in live {
            let zone = world.zone_of(entity);
            let kept = match group {
                PageGroup::Game => zone.is_none(),
                PageGroup::Shared => zone.is_some(),
                PageGroup::Own(own) => zone == Some(own),
            };
            assert!(kept, "{context}: {entity:?} of {zone:?} is on {group:?}");
        }
    }
    for (domain, bits) in world.storage.domain_bitsets.iter().enumerate() {
        for index in 0..world.entities.slots() as u32 {
            let there = placed.contains(&(domain, index));
            assert_eq!(bits.is_set(index), there, "{context}: {index} in {domain}");
        }
    }
}

/// Fails unless each group has the page its size gives it, as maintenance leaves them.
#[track_caller]
fn assert_grouped_by_size(world: &World, rows: usize, context: &str) {
    for (id, live) in live_rows(world) {
        let mut sizes: BTreeMap<Option<ZoneId>, usize> = BTreeMap::new();
        for entity in live {
            *sizes.entry(world.zone_of(entity)).or_default() += 1;
        }
        let group = world.page_group(id);
        for (zone, size) in sizes {
            let fits = match group {
                PageGroup::Game => true,
                PageGroup::Shared => size < rows,
                PageGroup::Own(_) => size >= rows / 4,
            };
            assert!(fits, "{context}: {size} rows of {zone:?} on {group:?}");
        }
    }
}

/// Returns whose page `entity`'s row of `domain` is on, and which.
#[track_caller]
pub(super) fn page_of(world: &World, entity: EntityId, domain: SemanticDomain) -> (PageGroup, u32) {
    let mut pages = world.rows_of(entity).map(|at| at.page_id);
    let page = pages.find(|id| world.storage.pages[*id as usize].domain == domain);
    let page = page.unwrap_or_else(|| panic!("{entity:?} has no row of {domain:?}"));
    (world.page_group(page), page)
}

/// Runs the world's maintenance `runs` times, as the frames do.
pub(super) fn maintain(world: &mut World, runs: usize) {
    let mut maintenance = EcsMaintenance::new();
    for _ in 0..runs {
        maintenance.tick(world);
    }
}

/// Puts `out` back in `world`, which takes it.
#[track_caller]
fn put_in(world: &mut World, out: DetachedZone) {
    let zone = out.zone();
    let refused = world.put_zone_in(out).is_err();
    assert!(!refused, "{zone:?} is refused");
}

/// Puts `out` in `world`, which refuses it, and returns it.
#[track_caller]
fn put_in_refused(world: &mut World, out: DetachedZone) -> DetachedZone {
    let zone = out.zone();
    match world.put_zone_in(out) {
        Ok(()) => panic!("{zone:?} is taken"),
        Err(out) => out,
    }
}

/// The entities of `out`, in order.
fn entities_of(out: &DetachedZone) -> Vec<EntityId> {
    let mut entities: Vec<EntityId> = out.entities().map(|(entity, _)| entity).collect();
    entities.sort_unstable_by_key(|entity| number(*entity));
    entities
}

/// How many entities [`settle`] makes.
const HOUSEHOLD: usize = 14;

/// Makes [`HOUSEHOLD`] entities of `zone`, holding every kind of component over three
/// domains: a tree, some with a marker alone, one with nothing, some dead rows behind them.
fn settle(world: &mut World, cast: &Cast, zone: Option<ZoneId>) -> Vec<EntityId> {
    world.set_active_zone(zone);
    let mut made = Vec::new();
    for n in 0..10 {
        let entity = world.spawn((Position(n), Velocity(n), RenderId(n)));
        if n % 2 == 0 {
            let text = NonCopyableComponent(format!("number {n}"));
            world.add_component(entity, text).expect("new");
        } else {
            world.add_component(entity, RenderTag).expect("new");
        }
        if n % 3 == 0 {
            let speed = SoaSpeed { x: n as f32 };
            world.add_component(entity, speed).expect("new");
        }
        if n < 6 {
            let noted = world.add_runtime_component(entity, cast.note, &note_of(n));
            noted.expect("new");
        }
        if n % 4 == 1 {
            let marked = world.add_runtime_component(entity, cast.mark, &ScriptValue::Unit);
            marked.expect("new");
        }
        made.push(entity);
    }
    made.push(world.spawn(RenderTag));
    let marked = world.spawn(());
    let mark = world.add_runtime_component(marked, cast.mark, &ScriptValue::Unit);
    mark.expect("new");
    made.push(marked);
    made.push(world.spawn((Transform::identity(), Name::new("a house"))));
    made.push(world.spawn(()));
    for (child, parent) in [(1, 0), (2, 0), (3, 1), (12, 3)] {
        assert!(world.set_parent(made[child], Some(made[parent])));
    }
    assert_eq!(made.len(), HOUSEHOLD);
    made
}

/// A world of three households: the game's, zone 1's and zone 2's.
struct Town {
    world: World,
    cast: Cast,
    game: Vec<EntityId>,
    first: Vec<EntityId>,
    second: Vec<EntityId>,
}

/// Returns a [`Town`] whose zones have pages of their own from `rows` rows on, maintained,
/// with no zone active.
fn town(rows: usize) -> Town {
    let (mut world, cast) = empty_world();
    world.set_zone_layout(rows);
    let game = settle(&mut world, &cast, None);
    let first = settle(&mut world, &cast, Some(zone(1)));
    let second = settle(&mut world, &cast, Some(zone(2)));
    world.set_active_zone(None);
    maintain(&mut world, 4);
    Town {
        world,
        cast,
        game,
        first,
        second,
    }
}

/// The layouts a test is run under: a page a group, some of each, and none of its own.
const LAYOUTS: [usize; 3] = [1, 8, usize::MAX];
