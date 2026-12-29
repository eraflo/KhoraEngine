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

//! A component whose `Clone` panics while a world parts from its photo leaves each entity
//! as it was or as the change makes it, and the world as able as before.

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};

use super::*;

thread_local! {
    /// How many clones of this test's fragile components succeed before one panics.
    static SPARED: Cell<Option<usize>> = const { Cell::new(None) };
    /// Whether one was cloned while a panic unwound: a second panic would end the process.
    static CLONED_UNWINDING: Cell<bool> = const { Cell::new(false) };
}

/// Counts one clone, and panics if it is the one to.
pub(in crate::ecs::tests) fn cloned() {
    if std::thread::panicking() {
        CLONED_UNWINDING.with(|cell| cell.set(true));
    }
    let spared = SPARED.with(Cell::get);
    SPARED.with(|cell| cell.set(spared.and_then(|spared| spared.checked_sub(1))));
    assert_ne!(spared, Some(0), "a fragile component is cloned");
}

/// Runs `change`, the clone after `spared` others panicking; whether one did.
pub(in crate::ecs::tests) fn breaks(spared: usize, change: impl FnOnce()) -> bool {
    SPARED.with(|cell| cell.set(Some(spared)));
    let broken = catch_unwind(AssertUnwindSafe(change)).is_err();
    SPARED.with(|cell| cell.set(None));
    let unwinding = CLONED_UNWINDING.with(|cell| cell.replace(false));
    assert!(!unwinding, "a component is cloned while a panic unwinds");
    broken
}

/// A component whose clone panics when told to. Each `N` is another type, so another
/// place in the order a page visits its columns.
#[derive(Debug, PartialEq)]
pub(in crate::ecs::tests) struct Fragile<const N: usize>(i32);
impl<const N: usize> Clone for Fragile<N> {
    fn clone(&self) -> Self {
        cloned();
        Self(self.0)
    }
}
impl<const N: usize> Component for Fragile<N> {}

/// A marker whose clone panics when told to.
#[derive(Debug, PartialEq)]
struct FragileMark;
impl Clone for FragileMark {
    fn clone(&self) -> Self {
        cloned();
        Self
    }
}
impl Component for FragileMark {}

/// Nine entities on two pages of `Spatial` and one of `Render`, the odd ones marked: the
/// last left a dead row at the head of the page it was spawned in.
pub(in crate::ecs::tests) fn fragile<const N: usize>() -> (World, Vec<EntityId>) {
    let (mut world, _) = empty_world();
    world.register_component::<Fragile<N>>(SemanticDomain::Spatial);
    world.register_component::<FragileMark>(SemanticDomain::Spatial);
    let last = world.spawn((Position(8), Fragile::<N>(8), RenderId(8)));
    let mut entities: Vec<EntityId> = (0..4)
        .map(|n| world.spawn((Position(n), Velocity(n), Fragile::<N>(n), RenderId(n))))
        .collect();
    entities.extend((4..8).map(|n| world.spawn((Position(n), Fragile::<N>(n), RenderId(n)))));
    entities.push(last);
    for entity in entities.iter().skip(1).step_by(2) {
        world.add_component(*entity, FragileMark).expect("new");
    }
    world.add_component(last, Velocity(8)).expect("new");
    (world, entities)
}

/// What one entity holds: its place, its speed, its fragile number, its render number and
/// whether it is marked.
pub(in crate::ecs::tests) type Row = (Option<i32>, Option<i32>, Option<i32>, Option<i32>, bool);

/// The row of an entity that holds nothing.
const BARE: Row = (None, None, None, None, false);

/// The row of each live entity, by index and generation.
pub(in crate::ecs::tests) type Rows = BTreeMap<(u32, u32), Row>;

/// Reads every entity's row, and fails unless each query yields what the entities hold.
#[track_caller]
pub(in crate::ecs::tests) fn rows<const N: usize>(world: &World) -> Rows {
    let mut rows = Rows::new();
    for entity in world.iter_entities() {
        let row = (
            world.get::<Position>(entity).map(|held| held.0),
            world.get::<Velocity>(entity).map(|held| held.0),
            world.get::<Fragile<N>>(entity).map(|held| held.0),
            world.get::<RenderId>(entity).map(|held| held.0),
            world.get::<FragileMark>(entity).is_some(),
        );
        rows.insert((entity.index, entity.generation), row);
    }
    assert_eq!(world.entity_count(), rows.len(), "the entities counted");
    assert_queried::<Position>(world, |held| held.0, &rows, |row| row.0);
    assert_queried::<Velocity>(world, |held| held.0, &rows, |row| row.1);
    assert_queried::<Fragile<N>>(world, |held| held.0, &rows, |row| row.2);
    assert_queried::<RenderId>(world, |held| held.0, &rows, |row| row.3);
    assert_queried::<FragileMark>(world, |_| 0, &rows, |row| row.4.then_some(0));
    rows
}

/// Fails unless a query over `T` yields each number `held` finds in `rows`, once.
#[track_caller]
fn assert_queried<T: Component>(
    world: &World,
    number: impl Fn(&T) -> i32,
    rows: &Rows,
    held: impl Fn(&Row) -> Option<i32>,
) {
    let yielded = world.query::<(EntityId, &T)>();
    let mut yielded: Vec<_> = yielded
        .map(|(entity, value)| ((entity.index, entity.generation), number(value)))
        .collect();
    yielded.sort_unstable();
    let expected = rows.iter().filter_map(|(id, row)| Some((*id, held(row)?)));
    let expected: Vec<_> = expected.collect();
    let name = std::any::type_name::<T>();
    assert_eq!(yielded, expected, "a query over `{name}`, against `get`");
}

/// What changes a world of [`fragile`] entities; done twice, it changes them once.
pub(in crate::ecs::tests) type Change = fn(&mut World, &[EntityId]);

/// Breaks `change` at each clone it makes in turn, on a world just photographed. Each time,
/// every entity is as it was or as `change` makes it, `change` made again succeeds, all
/// goes on as in a world nothing broke in, and the photo is unmoved.
fn assert_survived<const N: usize>(what: &str, change: Change) {
    let (mut whole, _) = fragile::<N>();
    let before = rows::<N>(&whole);
    let (_, entities) = fragile::<N>();
    change(&mut whole, &entities);
    let after = rows::<N>(&whole);
    go_on::<N>(&mut whole, &entities);
    let at_last = rows::<N>(&whole);

    for spared in 0.. {
        let context = format!("{what}, order {N}, broken after {spared} clones");
        let (mut world, entities) = fragile::<N>();
        let photo = world.photo();
        let broken = breaks(spared, || change(&mut world, &entities));
        assert!(broken || spared > 0, "{what}, order {N}: clones nothing");

        let left = rows::<N>(&world);
        assert_as_it_was_or_as_made(&left, &before, &after, &context);
        assert_eq!(rows::<N>(&photo), before, "{context}: the photo");
        if !broken {
            break;
        }

        change(&mut world, &entities);
        assert_same_known(&rows::<N>(&world), &after, &before, &context);
        go_on::<N>(&mut world, &entities);
        assert_same_known(&rows::<N>(&world), &at_last, &before, &context);
        assert_eq!(rows::<N>(&photo), before, "{context}: the photo at last");
    }
}

/// Fails unless each entity of `left` is as in `before` or as in `after`, one of neither
/// holding nothing, and only those `after` lost are gone.
#[track_caller]
fn assert_as_it_was_or_as_made(left: &Rows, before: &Rows, after: &Rows, context: &str) {
    for (id, row) in left {
        let made = after.get(id) == Some(row);
        let same = before.get(id).map_or(*row == BARE, |was| was == row);
        assert!(made || same, "{context}: {id:?} is left {row:?}");
    }
    for id in before.keys().filter(|id| !left.contains_key(id)) {
        assert!(!after.contains_key(id), "{context}: {id:?} is lost");
    }
}

/// Fails unless the entities of `known` are in `rows` as `expected` has them.
///
/// The others are numbered otherwise once a spawn was cut short.
#[track_caller]
fn assert_same_known(rows: &Rows, expected: &Rows, known: &Rows, context: &str) {
    for id in known.keys() {
        assert_eq!(rows.get(id), expected.get(id), "{context}: {id:?} then");
    }
}

/// Writes, moves and removes rows of every page of a [`fragile`] world, whoever is left.
pub(in crate::ecs::tests) fn go_on<const N: usize>(world: &mut World, entities: &[EntityId]) {
    for mut one in world.query_mut::<&mut Fragile<N>>() {
        one.0 += 1000;
    }
    let made = world.spawn((Position(50), Velocity(50), Fragile::<N>(50), FragileMark));
    for entity in entities {
        if world.remove_component::<Velocity>(*entity).is_err() && world.contains(*entity) {
            let sped = world.add_component(*entity, Velocity(77));
            sped.expect("not held");
        }
    }
    world.despawn(entities[2]);
    world.despawn(entities[6]);
    compact(world);
    let read = world.get::<Fragile<N>>(made);
    assert_eq!(read, Some(&Fragile(50)), "the one made last");
    let mut rows = world
        .storage
        .pages
        .iter()
        .flat_map(|page| page.entities.iter());
    assert!(
        rows.all(|entity| world.contains(*entity)),
        "a dead row is left"
    );
}

/// Checks a change with the fragile component at each place among the page's columns.
macro_rules! assert_survived_in_every_order {
    ($($change:ident),+) => {$(
        let name = stringify!($change);
        assert_survived::<0>(name, $change::<0>);
        assert_survived::<1>(name, $change::<1>);
        assert_survived::<2>(name, $change::<2>);
        assert_survived::<3>(name, $change::<3>);
        assert_survived::<4>(name, $change::<4>);
        assert_survived::<5>(name, $change::<5>);
    )+};
}

pub(in crate::ecs::tests) fn write_in_place<const N: usize>(
    world: &mut World,
    entities: &[EntityId],
) {
    world.get_mut::<Fragile<N>>(entities[1]).expect("held").0 = 101;
}

fn set_by_value<const N: usize>(world: &mut World, entities: &[EntityId]) {
    assert!(world.set_component(entities[5], Fragile::<N>(105)));
}

fn write_several<const N: usize>(world: &mut World, entities: &[EntityId]) {
    let several = [entities[1], entities[5]];
    for (n, one) in world
        .get_many_mut::<Fragile<N>, 2>(several)
        .into_iter()
        .enumerate()
    {
        one.expect("held").0 = 200 + n as i32;
    }
}

pub(in crate::ecs::tests) fn write_by_query<const N: usize>(world: &mut World, _: &[EntityId]) {
    for (place, one) in world.query_mut::<(&Position, &mut Fragile<N>)>() {
        let mut one = one;
        one.0 = 300 + place.0;
    }
}

#[test]
fn a_write_whose_copy_panics_leaves_the_world_whole() {
    assert_survived_in_every_order!(write_in_place, set_by_value, write_several, write_by_query);
}

pub(in crate::ecs::tests) fn spawn_beside<const N: usize>(world: &mut World, _: &[EntityId]) {
    let place = (Position(9), Velocity(9), Fragile::<N>(9), RenderId(9));
    world.spawn(place);
}

#[test]
fn a_spawn_whose_copy_panics_leaves_the_world_whole() {
    assert_survived_in_every_order!(spawn_beside);
}

pub(in crate::ecs::tests) fn join_a_page<const N: usize>(world: &mut World, entities: &[EntityId]) {
    // Held already when done again.
    let _ = world.add_component(entities[5], Velocity(5));
}

pub(in crate::ecs::tests) fn leave_a_page<const N: usize>(
    world: &mut World,
    entities: &[EntityId],
) {
    let _ = world.remove_component::<Velocity>(entities[1]);
}

fn lose_the_fragile_one<const N: usize>(world: &mut World, entities: &[EntityId]) {
    let _ = world.remove_component::<Fragile<N>>(entities[3]);
    compact(world);
}

pub(in crate::ecs::tests) fn leave_the_domain<const N: usize>(
    world: &mut World,
    entities: &[EntityId],
) {
    let _ = world.remove_component_domain::<Fragile<N>>(entities[0]);
    compact(world);
}

#[test]
fn a_migration_whose_copy_panics_leaves_the_world_whole() {
    assert_survived_in_every_order!(join_a_page, leave_a_page);
    assert_survived_in_every_order!(lose_the_fragile_one, leave_the_domain);
}

pub(in crate::ecs::tests) fn despawn_one<const N: usize>(world: &mut World, entities: &[EntityId]) {
    world.despawn(entities[0]);
    world.despawn(entities[5]);
}

#[test]
fn a_despawn_whose_copy_panics_leaves_the_world_whole() {
    assert_survived_in_every_order!(despawn_one);
}

pub(in crate::ecs::tests) fn reclaim<const N: usize>(world: &mut World, _: &[EntityId]) {
    compact(world);
}

#[test]
fn a_compaction_whose_copy_panics_leaves_the_world_whole() {
    assert_survived_in_every_order!(reclaim);
}

pub(in crate::ecs::tests) fn mark_one<const N: usize>(world: &mut World, entities: &[EntityId]) {
    let _ = world.add_component(entities[2], FragileMark);
}

fn unmark_one<const N: usize>(world: &mut World, entities: &[EntityId]) {
    let _ = world.remove_component::<FragileMark>(entities[3]);
}

#[test]
fn a_marker_whose_copy_panics_leaves_the_world_whole() {
    assert_survived_in_every_order!(mark_one, unmark_one);
}
