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

//! A world nobody edited, brought to another record: it is the world that record loads as.

use khora_core::math::Vec3;

use super::*;
use crate::ecs::{Changed, Component, ComponentKey, Light, Name, Tick, Transform};
use crate::scene::sheet::tests::laws::{for_each_case, random_edit, random_level, AUTHORS};
use crate::scene::sheet::tests::{at, edited, id, level, order_under, ordered, place};
use crate::scene::{apply, Identity};

/// Three entities, 2 and 3 under 1, each placed and named.
fn family() -> SceneRecord {
    level(|world| {
        let root = place(world, 1, (Transform::identity(), Name::new("root")));
        for n in [2, 3] {
            let child = place(world, n, (Transform::identity(), Name::new("child")));
            assert!(world.set_parent(child, Some(root)));
        }
    })
}

/// `record` with entity `n` renamed.
fn renamed(record: &SceneRecord, n: u64) -> SceneRecord {
    edited(record, |world| {
        let entity = at(world, n);
        world.get_mut::<Name>(entity).expect("named").0 = "renamed".to_owned();
    })
}

/// Whatever the record it is brought to, and every entity it keeps is the one it was.
#[test]
fn a_reconciled_world_is_the_one_a_load_gives() {
    for_each_case(|rng| {
        let from = random_level(rng, true);
        let to = random_edit(rng, &from, AUTHORS, true);
        let mut world = opened(&from);
        let before = entities(&world);

        let report = bring(&mut world, &from, &to);

        assert_is_a_load_of(&world, &to);
        assert_survivors_keep_their_entity(&before, &entities(&world));
        assert_eq!(world.entity_count(), to.entities.len());
        assert_eq!(disagreements(&report.entries), HashSet::new());
    });
}

/// Brought back to the record it came from, a world is the former one.
#[test]
fn a_world_brought_there_and_back_is_the_former_one() {
    for_each_case(|rng| {
        let from = random_level(rng, true);
        let to = random_edit(rng, &from, AUTHORS, true);
        let mut world = opened(&from);
        let before = entities(&world);
        bring(&mut world, &from, &to);
        let between = entities(&world);

        bring(&mut world, &to, &from);

        assert_is_a_load_of(&world, &from);
        let after = entities(&world);
        assert_survivors_keep_their_entity(&between, &after);
        for (id, entity) in &before {
            if between.contains_key(id) {
                assert_eq!(after.get(id), Some(entity), "{id:?} never left");
            }
        }
    });
}

#[test]
fn two_records_alike_bring_nothing() {
    let from = family();
    let mut world = opened(&from);
    let catalog = world.load_catalog();
    let nothing = Reconciliation::between(&from, &from, &catalog).expect("both read");
    assert!(nothing.is_empty());
    let something =
        Reconciliation::between(&from, &renamed(&from, 2), &catalog).expect("both read");
    assert!(!something.is_empty());

    let before = entities(&world);
    let report = nothing.commit(&mut world).expect("nothing to refuse");

    assert!(report.is_clean(), "{report:?}");
    assert_eq!(entities(&world), before);
    assert_is_a_load_of(&world, &from);
}

/// It is made from two records and a catalogue: no world, any thread.
#[test]
fn a_reconciliation_is_made_away_from_the_world() {
    let from = family();
    let to = renamed(&from, 2);
    let mut world = opened(&from);
    let catalog = world.load_catalog();

    let made = std::thread::scope(|scope| {
        scope
            .spawn(|| Reconciliation::between(&from, &to, &catalog))
            .join()
            .expect("the worker panicked")
    });

    made.expect("both read").commit(&mut world).expect("lands");
    assert_is_a_load_of(&world, &to);
}

#[test]
fn siblings_take_the_new_order() {
    let from = edited(&family(), |world| {
        let child = place(world, 4, Name::new("last"));
        let root = at(world, 1);
        assert!(world.set_parent(child, Some(root)));
    });
    let to = ordered(&from, Some(1), &[4, 2, 3]);
    let mut world = opened(&from);

    bring(&mut world, &from, &to);

    assert_eq!(order_under(&captured(&world), Some(1)), [4, 2, 3]);
}

/// The entities whose `T` was written after `since`, by the numbers the tests give them.
fn written<T: Component>(world: &World, since: Tick) -> Vec<u64> {
    let mut found: Vec<u64> = world
        .query::<(EntityId, Changed<T>)>()
        .since(since)
        .map(|(entity, ())| world.persistent_id(entity).expect("an id").to_bits())
        .collect();
    found.sort_unstable();
    found
}

/// What both records hold alike is not written again: whoever watches a component
/// hears only of the rows that moved.
#[test]
fn a_component_left_alone_is_not_written() {
    let from = level(|world| {
        for n in 1..=4 {
            place(
                world,
                n,
                (Transform::identity(), Name::new("here"), Light::point()),
            );
        }
    });
    let to = edited(&renamed(&from, 1), |world| {
        let (second, third) = (at(world, 2), at(world, 3));
        world.remove_component::<Light>(second).expect("it was lit");
        world
            .get_mut::<Transform>(third)
            .expect("placed")
            .translation = Vec3::new(3.0, 0.0, 0.0);
        place(world, 5, Transform::identity());
    });
    let mut world = World::new();
    world.observe(ComponentKey::of::<Transform>());
    world.observe(ComponentKey::of::<Name>());
    world.observe(ComponentKey::of::<Light>());
    apply(&mut world, &from, Identity::Keep).expect("loads");
    let since = world.current_tick();
    world.begin_run();
    world.end_run();

    bring(&mut world, &from, &to);

    assert_eq!(written::<Transform>(&world, since), [3, 5]);
    assert_eq!(written::<Name>(&world, since), [1]);
    assert_eq!(written::<Light>(&world, since), [0u64; 0]);
    assert_is_a_load_of(&world, &to);
}

/// A handle to the one that left names nothing, even once its identity is back.
#[test]
fn an_entity_that_left_and_returns_is_a_new_one() {
    let with = family();
    let without = edited(&with, |world| {
        let third = at(world, 3);
        assert_eq!(world.despawn_subtree(third), 1);
    });
    let mut world = opened(&with);
    let first = at(&world, 3);

    bring(&mut world, &with, &without);
    assert!(!world.contains(first));
    assert_eq!(world.entity_with_id(id(3)), None);
    bring(&mut world, &without, &with);

    assert_ne!(at(&world, 3), first);
    assert_is_a_load_of(&world, &with);
}
