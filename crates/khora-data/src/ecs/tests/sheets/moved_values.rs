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
//! Laying, wiping and pressing a sheet copy no value: none is cloned, each is dropped once,
//! and a component whose clone or drop panics leaves the world whole.

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};

use super::*;
use crate::ecs::tests::photo::panicking_copies::{
    breaks, despawn_one, fragile, go_on, join_a_page, leave_a_page, leave_the_domain, mark_one,
    reclaim, rows, spawn_beside, write_by_query, write_in_place, Change,
};
use crate::ecs::tests::photo::sharing::{add_one, clones_of, counted, parted, Counted};

#[test]
fn laying_wiping_and_pressing_clone_nothing() {
    let (mut world, entities) = counted();
    let mut sheet = None;
    assert_eq!(clones_of(|| sheet = Some(world.lay_sheet())), 0, "laid");
    let sheet = sheet.expect("laid");
    let written = clones_of(|| add_one(&mut world, entities[3]));
    assert_eq!(written, 10, "the first write copies its column");
    world.add_component(entities[4], Velocity(4)).expect("new");
    assert!(world.despawn(entities[5]));
    world.spawn((Counted(20), Position(20)));

    assert_eq!(clones_of(|| drop(wipe(&mut world, sheet))), 0, "wiped");
    let values: Vec<i32> = world.query::<&Counted>().map(|one| one.0).collect();
    assert_eq!(values, (0..10).collect::<Vec<_>>());

    // The photo holds the column again: the next write copies it once.
    assert_eq!(clones_of(|| add_one(&mut world, entities[3])), 10);
    assert_eq!(clones_of(|| add_one(&mut world, entities[3])), 0);
    let pressed = clones_of(|| assert_eq!(world.press_sheet(), Some(sheet)));
    assert_eq!(pressed, 0, "pressed");
    assert_eq!(world.get::<Counted>(entities[3]), Some(&Counted(5)));
}

/// A checkpoint pressed costs nothing more: its columns are the world's again.
#[test]
fn a_world_written_after_its_sheet_is_pressed_copies_nothing() {
    let (mut world, entities) = counted();
    world.lay_sheet();
    world.press_sheet().expect("laid");
    assert_eq!(clones_of(|| add_one(&mut world, entities[3])), 0);

    let sheet = world.lay_sheet();
    add_one(&mut world, entities[3]);
    wipe(&mut world, sheet);
    world.press_sheet().expect("laid");
    assert_eq!(clones_of(|| add_one(&mut world, entities[3])), 0);
    assert_eq!(world.get::<Counted>(entities[3]), Some(&Counted(5)));
}

#[test]
fn a_wiped_world_holds_every_value_where_its_photo_does() {
    let (mut world, cast) = crowd();
    let sheet = world.lay_sheet();
    assert_eq!(parted(&world, last_laid(&world).1, &cast), [], "laid");
    stir(&mut world, &cast);
    wipe(&mut world, sheet);
    assert_eq!(parted(&world, last_laid(&world).1, &cast), [], "wiped");
}

/// Changes made on a sheet, each cut short at every clone it makes, then wiped.
fn wiped_after<const N: usize>(change: Change) {
    let (whole, _) = fragile::<N>();
    let before = rows::<N>(&whole);
    for spared in 0.. {
        let context = format!("order {N}, broken after {spared} clones");
        let (mut world, entities) = fragile::<N>();
        let (mut twin, _) = fragile::<N>();
        let sheet = world.lay_sheet();
        let broken = breaks(spared, || change(&mut world, &entities));

        assert!(!breaks(0, || drop(wipe(&mut world, sheet))), "{context}");

        assert_eq!(rows::<N>(&world), before, "{context}: wiped");
        go_on::<N>(&mut world, &entities);
        go_on::<N>(&mut twin, &entities);
        let (went_on, expected) = (rows::<N>(&world), rows::<N>(&twin));
        for id in before.keys() {
            assert_eq!(went_on.get(id), expected.get(id), "{context}: {id:?}");
        }
        wipe(&mut world, sheet);
        assert_eq!(rows::<N>(&world), before, "{context}: wiped again");
        if !broken {
            break;
        }
    }
}

/// Whatever a panic left half-way is undone, and the wipe itself clones nothing to break.
#[test]
fn a_change_cut_short_by_a_panicking_clone_is_wiped_whole() {
    fn every_change<const N: usize>() {
        let changes: [Change; 9] = [
            write_in_place::<N>,
            write_by_query::<N>,
            spawn_beside::<N>,
            join_a_page::<N>,
            leave_a_page::<N>,
            leave_the_domain::<N>,
            despawn_one::<N>,
            reclaim::<N>,
            mark_one::<N>,
        ];
        changes.into_iter().for_each(wiped_after::<N>);
    }
    every_change::<0>();
    every_change::<2>();
    every_change::<5>();
}

// --- what a wipe and a press drop ---

thread_local! {
    /// How many [`Brittle`] of this test are alive.
    static ALIVE: Cell<i64> = const { Cell::new(0) };
    /// Whether the next [`Brittle`] dropped panics.
    static BREAKS: Cell<bool> = const { Cell::new(false) };
}

/// A component that counts itself, and whose drop panics once when told to.
#[derive(Debug, PartialEq)]
struct Brittle(i32);
impl Brittle {
    fn new(n: i32) -> Self {
        ALIVE.with(|alive| alive.set(alive.get() + 1));
        Self(n)
    }
}
impl Clone for Brittle {
    fn clone(&self) -> Self {
        Self::new(self.0)
    }
}
impl Drop for Brittle {
    fn drop(&mut self) {
        ALIVE.with(|alive| alive.set(alive.get() - 1));
        // Once: a second panic while the first unwinds would end the process.
        if BREAKS.with(|breaks| breaks.replace(false)) {
            panic!("a brittle component is dropped");
        }
    }
}
impl Component for Brittle {}

/// Runs `change`, the first [`Brittle`] it drops panicking; whether one did.
fn drops_badly(change: impl FnOnce()) -> bool {
    BREAKS.with(|breaks| breaks.set(true));
    let broken = catch_unwind(AssertUnwindSafe(change)).is_err();
    BREAKS.with(|breaks| breaks.set(false));
    broken
}

/// Six entities on two pages holding a [`Brittle`], and one on a third that does not.
fn brittle() -> (World, Vec<EntityId>) {
    let (mut world, _) = empty_world();
    world.register_component::<Brittle>(SemanticDomain::Spatial);
    let mut entities: Vec<EntityId> = (0..3)
        .map(|n| world.spawn((Brittle::new(n), Position(n), RenderId(n))))
        .collect();
    entities.extend((3..6).map(|n| world.spawn((Brittle::new(n), Velocity(n)))));
    entities.push(world.spawn((Position(6), RenderId(6))));
    (world, entities)
}

/// What each entity of [`brittle`] holds, in order, and how many entities there are.
#[track_caller]
fn read_brittle(world: &World, entities: &[EntityId]) -> (usize, Vec<Option<[i32; 4]>>) {
    let read = |entity: &EntityId| {
        world.contains(*entity).then(|| {
            let absent = -1;
            [
                world.get::<Brittle>(*entity).map_or(absent, |held| held.0),
                world.get::<Position>(*entity).map_or(absent, |held| held.0),
                world.get::<Velocity>(*entity).map_or(absent, |held| held.0),
                world.get::<RenderId>(*entity).map_or(absent, |held| held.0),
            ]
        })
    };
    let queried = world.query::<(EntityId, &Brittle)>();
    for (entity, held) in queried {
        assert_eq!(world.get::<Brittle>(entity), Some(held), "{entity:?}");
    }
    (world.entity_count(), entities.iter().map(read).collect())
}

/// Writes, moves, adds and removes [`Brittle`]s of both pages.
fn stir_brittle(world: &mut World, entities: &[EntityId]) {
    for mut one in world.query_mut::<&mut Brittle>() {
        one.0 += 100;
    }
    world.add_component(entities[1], Velocity(1)).expect("new");
    world.remove_component::<Brittle>(entities[4]).expect("on");
    world.add_component(entities[6], Brittle::new(6)).expect("");
    assert!(world.despawn(entities[2]));
    world.spawn((Brittle::new(50), Position(50)));
}

#[test]
fn every_value_of_a_sheet_wiped_or_pressed_is_dropped_once() {
    let (mut world, entities) = brittle();
    let then = read_brittle(&world, &entities);
    let sheet = world.lay_sheet();
    for _ in 0..3 {
        stir_brittle(&mut world, &entities);
        wipe(&mut world, sheet);
        assert_eq!(read_brittle(&world, &entities), then);
        assert_eq!(ALIVE.with(Cell::get), 6, "what was played is dropped");
    }
    stir_brittle(&mut world, &entities);
    world.press_sheet().expect("laid");
    compact(&mut world);
    // Five of the six, less the one removed and the one despawned, and two made.
    assert_eq!(world.query::<&Brittle>().count(), 6);
    assert_eq!(ALIVE.with(Cell::get), 6, "the photo is dropped");
    drop(world);
    assert_eq!(ALIVE.with(Cell::get), 0);
}

/// What the world held is dropped last: the world is put back whatever a drop does.
#[test]
fn a_component_whose_drop_panics_leaves_a_wiped_world_whole() {
    let (mut world, entities) = brittle();
    let then = read_brittle(&world, &entities);
    let sheet = world.lay_sheet();
    stir_brittle(&mut world, &entities);

    let broken = drops_badly(|| drop(world.wipe_sheet()));

    assert!(broken, "the premise: a value played since is dropped");
    assert_eq!(read_brittle(&world, &entities), then, "put back");
    assert_eq!(last_laid(&world).0, sheet, "still laid");
    stir_brittle(&mut world, &entities);
    compact(&mut world);
    wipe(&mut world, sheet);
    assert_eq!(read_brittle(&world, &entities), then, "put back again");
}

#[test]
fn a_component_whose_drop_panics_leaves_a_pressed_world_whole() {
    let (mut world, entities) = brittle();
    world.lay_sheet();
    stir_brittle(&mut world, &entities);
    let played = read_brittle(&world, &entities);

    let broken = drops_badly(|| {
        world.press_sheet();
    });

    assert!(broken, "the premise: the photo alone held a value");
    assert_eq!(read_brittle(&world, &entities), played, "as played");
    assert_eq!(world.laid_sheets().count(), 0, "pressed all the same");
    assert!(world.wipe_sheet().is_none());
    assert_every_index_serves(&mut world, "pressed");
}
