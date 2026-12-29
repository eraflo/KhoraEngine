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
//! The ids of a world put back: those of its photo return, those made since never do, and
//! those held for a load or a script stay held.

use super::*;

/// Fails unless spawns, reservations and holds, `many` of each, all give new ids, none of
/// them at an index of `kept`.
#[track_caller]
pub(in crate::ecs::tests) fn assert_none_is_given(
    world: &mut World,
    kept: &[EntityId],
    many: usize,
) {
    let reserver = world.reserver();
    let mut given: Vec<EntityId> = (0..many).map(|_| world.spawn(Position(-1))).collect();
    given.extend((0..many).map(|_| reserver.reserve()));
    let holds = [world.hold_reservations(), world.hold_freed()];
    for hold in &holds {
        given.extend((0..many).map(|_| hold.reserve()));
    }
    given.extend((0..many).map(|_| world.reserve_entity()));
    world.ready_reservations(many);
    given.extend((0..many).map(|_| reserver.reserve()));

    let distinct: HashSet<u32> = given.iter().map(|id| id.index).collect();
    assert_eq!(distinct.len(), given.len(), "an index is given twice");
    for id in kept {
        assert!(!distinct.contains(&id.index), "{id:?} is a photo's");
    }
}

#[test]
fn an_entity_destroyed_since_returns_under_its_id() {
    let (mut world, cast) = crowd();
    let [first, second] = [cast.entities[4], cast.entities[7]];
    let known = world.persistent_id(first).expect("alive");
    let sheet = world.lay_sheet();
    assert!(world.despawn(first));
    assert!(world.despawn(second));
    assert_eq!(world.entity_with_id(known), None);
    world.release_unspent();
    wipe(&mut world, sheet);

    assert_eq!(world.get::<Position>(first), Some(&Position(4)));
    assert_eq!(world.get::<RenderId>(second), Some(&RenderId(7)));
    assert_eq!(world.entity_with_id(known), Some(first));
    assert_eq!(world.persistent_id(first), Some(known));
    assert_eq!(world.entity_count(), 8);
}

/// Its index waits for it: whoever asks for an id is given another.
#[test]
fn the_index_of_an_entity_a_photo_holds_is_given_to_no_one() {
    let (mut world, cast) = crowd();
    let then = Held::of(&world);
    let sheet = world.lay_sheet();
    let gone = [2, 4, 7].map(|n| cast.entities[n]);
    for entity in gone {
        assert!(world.despawn(entity));
        assert!(!world.contains(entity));
        assert!(!world.despawn(entity), "dead once");
    }
    assert_none_is_given(&mut world, &gone, 12);
    world.release_unspent();
    assert_none_is_given(&mut world, &gone, 12);

    wipe(&mut world, sheet);
    assert_put_back(&world, &then, "wiped");
    // They are alive again, so no more to be given than before.
    assert_none_is_given(&mut world, &cast.entities, 12);
}

#[test]
fn no_entity_id_comes_back_after_a_wipe() {
    let (mut world, cast) = crowd();
    // Two slots free as the sheet is laid: the first ids made on it take them.
    assert!(world.despawn(cast.entities[3]));
    assert!(world.despawn(cast.entities[5]));
    let mut ever: HashSet<EntityId> = cast.entities.iter().copied().collect();
    let sheet = world.lay_sheet();

    for round in 0..5 {
        let mut made = Vec::new();
        for n in 0..6 {
            let entity = world.spawn((Position(n), RenderId(n)));
            assert!(ever.insert(entity), "round {round}: {entity:?} came back");
            made.push(entity);
        }
        // Some die before the wipe, and their slots are taken again.
        assert!(world.despawn(made[1]));
        assert!(world.despawn(made[4]));
        for n in 0..3 {
            let entity = world.spawn(Position(n));
            assert!(ever.insert(entity), "round {round}: {entity:?} came back");
            made.push(entity);
        }
        let reserver = world.reserver();
        let reserved = reserver.reserve();
        assert!(world.spawn_at(reserved, Position(7)));
        assert!(ever.insert(reserved), "round {round}: {reserved:?}");
        made.push(reserved);

        wipe(&mut world, sheet);
        assert_eq!(world.entity_count(), 6, "round {round}");
        for entity in made {
            assert!(!world.contains(entity), "round {round}: {entity:?}");
            assert_eq!(world.get::<Position>(entity), None);
            assert_eq!(world.persistent_id(entity), None);
            assert!(!world.despawn(entity));
        }
    }
    let slots = world.entities.slots();
    assert!(slots < 32, "wiped indices serve again: {slots} slots");
    assert_every_index_serves(&mut world, "wiped five times");
}

/// An identity given on the sheet names nothing after the wipe, and is given to no one.
#[test]
fn an_identity_given_since_is_not_given_again() {
    let (mut world, cast) = crowd();
    let sheet = world.lay_sheet();
    let known = world.persistent_id(cast.entities[0]);
    let renamed = PersistentId::authored(99);
    world.set_persistent_id(cast.entities[0], renamed);
    let mut given = HashSet::new();
    for _ in 0..3 {
        for n in 0..4 {
            let made = world.spawn(Position(n));
            let id = world.persistent_id(made).expect("alive");
            assert!(given.insert(id), "{id:?} names a second entity");
        }
        wipe(&mut world, sheet);
        assert!(given.iter().all(|id| world.entity_with_id(*id).is_none()));
    }
    assert_eq!(world.persistent_id(cast.entities[0]), known);
    assert_eq!(world.entity_with_id(renamed), None);
}

#[test]
fn ids_held_for_a_load_stay_held_over_a_wipe() {
    let (mut world, _) = crowd();
    let then = Held::of(&world);
    let before = world.hold_reservations();
    let early = [before.reserve(), before.reserve()];
    let sheet = world.lay_sheet();
    let made = world.spawn(Position(30));
    assert!(world.despawn(made));
    // Slots freed on the sheet, then fresh ones.
    let since = world.hold_freed();
    let late = [since.reserve(), since.reserve(), since.reserve()];

    wipe(&mut world, sheet);
    let held = [early.as_slice(), &late].concat();
    assert_put_back(&world, &then, "wiped");
    assert_none_is_given(&mut world, &held, 10);
    world.release_unspent();
    assert_none_is_given(&mut world, &held, 10);

    let count = world.entity_count();
    for (hold, id) in [(&before, early[1]), (&since, late[0]), (&since, late[2])] {
        assert!(world.commit_held(hold, &[id]), "{id:?} is still held");
        assert!(!world.commit_held(hold, &[id]), "{id:?} is committed once");
        world.add_component(id, Position(31)).expect("alive");
    }
    assert_eq!(world.entity_count(), count + 3);
}

/// A load that landed on the sheet is undone with it: what it brought to life is gone.
#[test]
fn an_id_held_at_the_lay_and_committed_since_is_gone_for_good() {
    let (mut world, _) = crowd();
    let hold = world.hold_reservations();
    let id = hold.reserve();
    let sheet = world.lay_sheet();
    assert!(world.commit_held(&hold, &[id]));
    world.add_component(id, Position(40)).expect("alive");

    wipe(&mut world, sheet);
    assert!(!world.contains(id));
    assert!(!world.commit_held(&hold, &[id]), "it was committed");
    drop(hold);
    for _ in 0..20 {
        assert_ne!(world.spawn(()), id);
    }
    assert_every_index_serves(&mut world, "its slot");
}

/// What a hold gave back on the sheet is given once after the wipe, not twice.
#[test]
fn ids_given_back_since_are_given_once_after_a_wipe() {
    let (mut world, _) = crowd();
    let hold = world.hold_reservations();
    let _early: Vec<EntityId> = (0..4).map(|_| hold.reserve()).collect();
    let sheet = world.lay_sheet();
    drop(hold);
    let since = world.hold_freed();
    let _late: Vec<EntityId> = (0..4).map(|_| since.reserve()).collect();
    wipe(&mut world, sheet);
    drop(since);

    let count = world.entity_count();
    let made: HashSet<EntityId> = (0..30).map(|_| world.spawn(Position(1))).collect();
    assert_eq!(made.len(), 30, "an id is given twice");
    assert_eq!(world.entity_count(), count + 30);
    assert_every_index_serves(&mut world, "given back");
}

/// A script reserved in its turn, the world was put back, then its spawn is applied.
#[test]
fn an_id_a_script_reserved_can_still_be_spawned_after_a_wipe() {
    let (mut world, _) = crowd();
    let reserver = world.reserver();
    let early = reserver.reserve();
    let sheet = world.lay_sheet();
    let late = reserver.reserve();
    wipe(&mut world, sheet);

    for id in [early, late] {
        assert!(!world.contains(id));
        assert!(world.spawn_at(id, Position(5)), "{id:?} was handed out");
        assert_eq!(world.get::<Position>(id), Some(&Position(5)));
    }
    let same = std::sync::Arc::ptr_eq(&reserver, &world.reserver());
    assert!(same, "a script goes on with the reserver it has");
}
