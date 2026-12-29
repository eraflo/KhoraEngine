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

//! A component whose `Clone` or `Drop` panics while a zone is taken out, put in or forgotten
//! leaves the world whole.

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};

use super::*;
use crate::ecs::tests::photo::panicking_copies::{breaks, fragile, rows};
use crate::ecs::Component;

/// [`fragile`] entities, the odd ones of zone 1 and the even ones of zone 2, under a layout
/// of `rows` rows.
fn divided<const N: usize>(rows: usize) -> (World, Vec<EntityId>) {
    let (mut world, entities) = fragile::<N>();
    world.set_zone_layout(rows);
    for (n, entity) in entities.iter().enumerate() {
        let of = zone(if n % 2 == 1 { 1 } else { 2 });
        assert!(world.move_to_zone(*entity, Some(of)));
    }
    maintain(&mut world, 3);
    (world, entities)
}

/// Returns the zone of each entity.
fn zones_of(world: &World, entities: &[EntityId]) -> Vec<Option<ZoneId>> {
    entities.iter().map(|one| world.zone_of(*one)).collect()
}

/// Breaks a taking out at each clone it makes in turn, a photo sharing every column: the
/// zone is all there still, and leaves when asked again.
#[track_caller]
fn assert_all_or_nothing_leaves<const N: usize>(layout: usize) {
    for spared in 0.. {
        let context = format!("order {N}, {layout} rows, broken after {spared} clones");
        let (mut world, entities) = divided::<N>(layout);
        let before = rows::<N>(&world);
        let zones = zones_of(&world, &entities);
        let photo = world.photo();
        let mut out = None;
        let broken = breaks(spared, || out = Some(world.take_zone_out(zone(1))));
        if broken {
            assert_eq!(rows::<N>(&world), before, "{context}");
            assert_eq!(zones_of(&world, &entities), zones, "{context}");
            assert_zones_agree(&world, &context);
            out = Some(world.take_zone_out(zone(1)));
        }

        let out = out.expect("taken out");
        let mut left = before.clone();
        left.retain(|(index, _), _| {
            let n = entities.iter().position(|one| one.index == *index);
            n.expect("an entity") % 2 == 0
        });
        assert_eq!(rows::<N>(&world), left, "{context}: taken out");
        put_in(&mut world, out);
        assert_eq!(rows::<N>(&world), before, "{context}: put back");
        assert_eq!(rows::<N>(&photo), before, "{context}: the photo");
        if !broken {
            break;
        }
    }
}

#[test]
fn a_zone_whose_copy_panics_as_it_leaves_stays_whole() {
    for layout in [1, usize::MAX] {
        assert_all_or_nothing_leaves::<0>(layout);
        assert_all_or_nothing_leaves::<1>(layout);
        assert_all_or_nothing_leaves::<2>(layout);
        assert_all_or_nothing_leaves::<3>(layout);
    }
}

/// Breaks a putting in at each clone it makes in turn: those there already are as they were,
/// and the world goes on.
#[track_caller]
fn assert_a_failed_return_harms_no_other<const N: usize>(layout: usize) {
    for spared in 0.. {
        let context = format!("order {N}, {layout} rows, broken after {spared} clones");
        let (mut world, entities) = divided::<N>(layout);
        let whole = rows::<N>(&world);
        let out = world.take_zone_out(zone(1));
        let before = rows::<N>(&world);
        let photo = world.photo();
        let broken = breaks(spared, || put_in(&mut world, out));
        let after = rows::<N>(&world);
        let expected = if broken { &before } else { &whole };
        assert_eq!(after, *expected, "{context}");
        assert_eq!(rows::<N>(&photo), before, "{context}: the photo");
        assert_zones_agree(&world, &context);

        let made = world.spawn((Position(50), RenderId(50)));
        assert!(!entities.contains(&made), "{context}: an id given twice");
        assert_eq!(rows::<N>(&world).len(), expected.len() + 1, "{context}");
        if !broken {
            break;
        }
    }
}

#[test]
fn a_zone_whose_copy_panics_as_it_returns_harms_no_other() {
    for layout in [1, usize::MAX] {
        assert_a_failed_return_harms_no_other::<0>(layout);
        assert_a_failed_return_harms_no_other::<1>(layout);
        assert_a_failed_return_harms_no_other::<2>(layout);
        assert_a_failed_return_harms_no_other::<3>(layout);
    }
}

/// Breaks a putting in at each clone it makes in turn, the zone's columns being those of the
/// world it is read as: no row of it is there, and those two worlds are as they were.
#[track_caller]
fn assert_a_failed_return_of_a_zone_read_harms_no_other<const N: usize>() {
    for spared in 0.. {
        let context = format!("order {N}, broken after {spared} clones");
        let (mut world, _) = divided::<N>(usize::MAX);
        let whole = rows::<N>(&world);
        let out = world.take_zone_out(zone(1));
        let before = rows::<N>(&world);
        let read = out.to_world();
        let left = rows::<N>(&read);
        let broken = breaks(spared, || put_in(&mut world, out));
        assert!(broken || spared > 0, "{context}: its columns are shared");
        let expected = if broken { &before } else { &whole };
        assert_eq!(rows::<N>(&world), *expected, "{context}");
        assert_eq!(rows::<N>(&read), left, "{context}: the zone read");
        assert_zones_agree(&world, &context);
        world.spawn((Position(50), RenderId(50)));
        maintain(&mut world, 2);
        assert_eq!(rows::<N>(&world).len(), expected.len() + 1, "{context}");
        if !broken {
            break;
        }
    }
}

#[test]
fn a_zone_read_as_a_world_whose_copy_panics_as_it_returns_harms_no_other() {
    assert_a_failed_return_of_a_zone_read_harms_no_other::<0>();
    assert_a_failed_return_of_a_zone_read_harms_no_other::<1>();
    assert_a_failed_return_of_a_zone_read_harms_no_other::<2>();
    assert_a_failed_return_of_a_zone_read_harms_no_other::<3>();
}

thread_local! {
    /// How many drops of a [`Brittle`] succeed before one panics.
    static SPARED: Cell<Option<usize>> = const { Cell::new(None) };
}

/// A component whose drop panics when told to.
#[derive(Debug, Clone, PartialEq)]
struct Brittle(i32);
impl Component for Brittle {}
impl Drop for Brittle {
    fn drop(&mut self) {
        let spared = SPARED.with(Cell::get);
        SPARED.with(|cell| cell.set(spared.and_then(|spared| spared.checked_sub(1))));
        assert_ne!(spared, Some(0), "a brittle component is dropped");
    }
}

/// Runs `change`, the drop after `spared` others panicking; whether one did.
fn drops_break(spared: usize, change: impl FnOnce()) -> bool {
    SPARED.with(|cell| cell.set(Some(spared)));
    let broken = catch_unwind(AssertUnwindSafe(change)).is_err();
    SPARED.with(|cell| cell.set(None));
    broken
}

/// What each entity of `world` holds, a query agreeing.
#[expect(clippy::type_complexity, reason = "a row a test compares whole")]
#[track_caller]
fn brittle_rows(world: &World) -> Vec<((u32, u32), Option<i32>, Option<i32>)> {
    let entities: Vec<EntityId> = world.iter_entities().collect();
    let rows: Vec<_> = (entities.iter())
        .map(|entity| {
            let brittle = world.get::<Brittle>(*entity).map(|held| held.0);
            let render = world.get::<RenderId>(*entity).map(|held| held.0);
            (number(*entity), brittle, render)
        })
        .collect();
    let queried = world.query::<(EntityId, &Brittle)>();
    let mut queried: Vec<_> = queried
        .map(|(entity, held)| (number(entity), held.0))
        .collect();
    queried.sort_unstable();
    let held = rows
        .iter()
        .filter_map(|(id, held, _)| Some((*id, (*held)?)));
    let held: Vec<_> = held.collect();
    assert_eq!(queried, held, "a query, against `get`");
    assert_eq!(world.entity_count(), rows.len(), "the entities counted");
    rows
}

/// Eight entities of zones 0 and 1 in turn, each brittle.
fn brittle(layout: usize) -> World {
    let (mut world, _) = empty_world();
    world.register_component::<Brittle>(SemanticDomain::Spatial);
    world.set_zone_layout(layout);
    for n in 0..8 {
        world.set_active_zone(Some(zone(n % 2)));
        world.spawn((Brittle(n as i32), RenderId(n as i32)));
    }
    maintain(&mut world, 2);
    world
}

/// Each entity of the zone is as it was, or gone.
#[test]
fn a_zone_whose_drop_panics_as_it_leaves_harms_no_other() {
    for layout in [1, usize::MAX] {
        for spared in 0.. {
            let context = format!("{layout} rows, broken after {spared} drops");
            let mut world = brittle(layout);
            let whole = brittle_rows(&world);
            let broken = drops_break(spared, || {
                // Forgotten, not dropped: its own drops are not what is broken here.
                std::mem::forget(world.take_zone_out(zone(0)));
            });
            let after = brittle_rows(&world);
            for row in &after {
                assert!(whole.contains(row), "{context}: {row:?}");
            }
            let left = whole.iter().skip(1).step_by(2);
            for row in left {
                assert!(after.contains(row), "{context}: {row:?} is lost");
            }
            assert_zones_agree(&world, &context);
            if !broken {
                assert_eq!(after.len(), 4, "{context}");
                break;
            }
        }
    }
}

#[test]
fn a_zone_whose_drop_panics_as_it_is_forgotten_harms_no_other() {
    for layout in [1, usize::MAX] {
        for spared in 0.. {
            let context = format!("{layout} rows, broken after {spared} drops");
            let mut world = brittle(layout);
            let out = world.take_zone_out(zone(0));
            let left = brittle_rows(&world);
            assert_eq!(left.len(), 4, "{context}: taken out");
            let broken = drops_break(spared, || world.forget_zone(out));
            assert!(broken || spared == 4, "{context}: four are dropped");

            assert_eq!(brittle_rows(&world), left, "{context}: forgotten");
            let made: HashSet<EntityId> = (0..20).map(|_| world.spawn(RenderId(9))).collect();
            assert_eq!(made.len(), 20, "{context}: an id given twice");
            assert_eq!(brittle_rows(&world).len(), 24, "{context}");
            if !broken {
                break;
            }
        }
    }
}
