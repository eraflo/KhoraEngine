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

//! What a load does to the world it lands in: its pages, what is seen as changed, the photos
//! taken before, and what is left of one that does not land.

mod changes;
mod not_landed;
mod pages;
mod panicking_copies;
mod photos;
mod random_loads;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_macros::Component;
use serde::{Deserialize, Serialize, Serializer};

use super::photo::panicking_copies::cloned;
use super::sheets::assert_every_index_serves;
use super::zones::{assert_pages_keep_their_zones, live_rows, maintain, page_of};
use crate::ecs::page_group::PageGroup;
use crate::ecs::{Children, EntityDirectory, Name, Parent, SemanticDomain, World};
use crate::scene::{
    capture_world, prepare_with, prepare_zone_with, write_scene_file, CompactEncoding, Identity,
    NoLevels, NoStamps, Prepared, SceneRecord, ZoneOpening,
};
use crate::tests::zone::zone;

thread_local! {
    /// How many copies of a [`Tally`] this thread made.
    static COPIES: Cell<usize> = const { Cell::new(0) };
    /// How many of them live on this thread.
    static ALIVE: Cell<isize> = const { Cell::new(0) };
}

/// A number that counts its copies and how many of it are alive.
#[derive(Debug, PartialEq, Deserialize)]
#[serde(from = "u32")]
struct Tally(u32);

impl From<u32> for Tally {
    fn from(number: u32) -> Self {
        ALIVE.set(ALIVE.get() + 1);
        Self(number)
    }
}

impl Default for Tally {
    fn default() -> Self {
        Self::from(0)
    }
}

impl Clone for Tally {
    fn clone(&self) -> Self {
        cloned();
        COPIES.set(COPIES.get() + 1);
        Self::from(self.0)
    }
}

impl Drop for Tally {
    fn drop(&mut self) {
        ALIVE.set(ALIVE.get() - 1);
    }
}

impl Serialize for Tally {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u32(self.0)
    }
}

/// What a level is made of, on its `Spatial` pages.
#[derive(Debug, Clone, PartialEq, Default, Component)]
#[component(domain = Spatial)]
struct LandedCargo(Tally);

/// The same, on its `Render` pages.
#[derive(Debug, Clone, PartialEq, Default, Component)]
#[component(domain = Render)]
struct LandedLabel(Tally);

/// A marker, held by one in four of a level.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Spatial)]
struct LandedMark;

/// Runs `change`, and returns how many copies of a [`Tally`] it made.
fn copies_made_by(change: impl FnOnce()) -> usize {
    COPIES.set(0);
    change();
    COPIES.get()
}

/// Returns how many values of a [`Tally`] are alive on this thread.
fn values_alive() -> isize {
    ALIVE.get()
}

/// Spawns `count` authored entities numbered from `first`, each on a page of two domains.
fn stock(world: &mut World, first: u32, count: u32) -> Vec<EntityId> {
    let spawned = (first..first + count).map(|n| {
        let goods = (LandedCargo(n.into()), LandedLabel(n.into()));
        let entity = match n % 4 {
            0 => world.spawn((goods.0, goods.1, LandedMark)),
            _ => world.spawn(goods),
        };
        world.mark_authored(entity).expect("alive");
        entity
    });
    spawned.collect()
}

/// Returns the record of the world `build` makes.
fn level(build: impl FnOnce(&mut World)) -> SceneRecord {
    let mut world = World::new();
    build(&mut world);
    capture_world(&world).expect("captures")
}

/// Returns a level of `count` entities [`stock`] makes, numbered from 100, the second and the
/// third under the first.
fn family_of(count: u32) -> SceneRecord {
    level(|world| {
        let made = stock(world, 100, count);
        for child in &made[1..3] {
            assert!(world.set_parent(*child, Some(made[0])));
        }
    })
}

/// Prepares `level` for `world` without it, to open as `zone` when given one.
#[track_caller]
fn prepared(world: &World, level: &SceneRecord, zone: Option<ZoneId>) -> Prepared {
    let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
    let Some(zone) = zone else {
        return prepare_with(&catalog, hold, level.clone()).expect("prepares");
    };
    let file = write_scene_file(level, &CompactEncoding).expect("encodes");
    let opening = ZoneOpening {
        zone,
        level: AssetUUID::new_v5("levels/wood.kscene"),
        file: &file,
        sheet: None,
        had: &BTreeSet::new(),
        directory: &EntityDirectory::default(),
        away: &[],
        levels: &NoLevels,
        without: &[],
    };
    let (load, said) = prepare_zone_with(&catalog, hold, opening, &NoStamps).expect("prepares");
    assert_eq!(said, [], "nothing is adapted");
    load
}

/// Commits `load`, and returns the entities it brings.
fn land(world: &mut World, load: Prepared) -> Vec<EntityId> {
    let applied = load.commit(world, Identity::Keep);
    let entities = applied.entities.into_iter();
    entities.map(|(_, entity)| entity).collect()
}

/// Returns what tells `entity` from any other, in order.
fn number(entity: EntityId) -> (u32, u32) {
    (entity.index, entity.generation)
}

/// Returns the numbers of `entities`, in order.
fn numbers<'e>(entities: impl IntoIterator<Item = &'e EntityId>) -> BTreeSet<(u32, u32)> {
    entities.into_iter().copied().map(number).collect()
}

/// What one entity is and holds.
#[derive(Debug, Clone, PartialEq)]
struct Holding {
    id: PersistentId,
    zone: Option<ZoneId>,
    cargo: Option<u32>,
    label: Option<u32>,
    marked: bool,
    name: Option<String>,
    parent: Option<(u32, u32)>,
    children: Vec<(u32, u32)>,
}

/// Every live entity of a world, by its number.
type Holdings = BTreeMap<(u32, u32), Holding>;

/// Reads `world` whole, and fails unless its queries yield what its entities hold.
#[track_caller]
fn holdings(world: &World) -> Holdings {
    let mut all = Holdings::new();
    for entity in world.iter_entities() {
        let id = world.persistent_id(entity).expect("alive");
        assert_eq!(world.entity_with_id(id), Some(entity), "known by {id:?}");
        let children = world.get::<Children>(entity);
        let holding = Holding {
            id,
            zone: world.zone_of(entity),
            cargo: world.get::<LandedCargo>(entity).map(|held| held.0 .0),
            label: world.get::<LandedLabel>(entity).map(|held| held.0 .0),
            marked: world.get::<LandedMark>(entity).is_some(),
            name: world.get::<Name>(entity).map(|name| name.0.clone()),
            parent: world.get::<Parent>(entity).map(|parent| number(parent.0)),
            children: children.map_or_else(Vec::new, |held| {
                held.0.iter().copied().map(number).collect()
            }),
        };
        all.insert(number(entity), holding);
    }
    assert_eq!(world.entity_count(), all.len(), "the entities counted");

    let cargo = world.query::<(EntityId, &LandedCargo, Option<&LandedLabel>)>();
    let mut queried: Vec<_> = cargo
        .map(|(entity, cargo, label)| (number(entity), cargo.0 .0, label.map(|held| held.0 .0)))
        .collect();
    queried.sort_unstable();
    let held =
        (all.iter()).filter_map(|(one, holding)| Some((*one, holding.cargo?, holding.label)));
    assert_eq!(
        queried,
        held.collect::<Vec<_>>(),
        "a query over two domains"
    );
    let marks = world.query::<(EntityId, &LandedMark)>();
    let mut queried: Vec<_> = marks.map(|(entity, _)| number(entity)).collect();
    queried.sort_unstable();
    let held = all.iter().filter(|(_, holding)| holding.marked);
    let held: Vec<_> = held.map(|(one, _)| *one).collect();
    assert_eq!(queried, held, "a marker's query");
    all
}

/// Fails unless every entity of `before` is in `after` as it was.
#[track_caller]
fn assert_all_kept(before: &Holdings, after: &Holdings, context: &str) {
    for (one, holding) in before {
        assert_eq!(after.get(one), Some(holding), "{context}: {one:?}");
    }
}
