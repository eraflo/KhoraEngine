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

//! Who is asleep: the entities of a zone out of the world, until it is back or forgotten.

use super::*;
use crate::ecs::tests::sheets::entity_ids::assert_none_is_given;
use crate::ecs::tests::sheets::wipe;
use crate::ecs::{EntityDirectory, Traveller};

/// Fails unless each of `entities` is asleep, or none of them is.
#[track_caller]
fn assert_asleep(world: &World, entities: &[EntityId], expected: bool, context: &str) {
    for entity in entities {
        assert_eq!(world.is_asleep(*entity), expected, "{context}: {entity:?}");
    }
}

#[test]
fn an_entity_is_asleep_while_its_zone_is_out() {
    for rows in LAYOUTS {
        let Town {
            mut world,
            game,
            first,
            second,
            ..
        } = town(rows);
        let (dead, left) = (game[13], first[13]);
        assert!(world.despawn(dead) && world.despawn(left));
        let (staying, sleeping) = ([&game[..13], &second].concat(), &first[..13]);
        let nowhere = world.nowhere_entity().expect("reserved from the start");
        let held = world.reserve_entity();
        let unknown = EntityId {
            index: 1 << 20,
            generation: 0,
        };
        let other_life = EntityId {
            generation: first[0].generation + 1,
            ..first[0]
        };
        let never = [
            &staying[..],
            &[dead, left, nowhere, held, unknown, other_life],
        ]
        .concat();
        assert_asleep(&world, sleeping, false, "in the world");

        let out = world.take_zone_out(zone(1));
        assert_asleep(&world, sleeping, true, "out");
        assert_asleep(&world, &never, false, "out");
        assert!(sleeping.iter().all(|one| !world.contains(*one)));

        put_in(&mut world, out);
        assert_asleep(&world, sleeping, false, "put back");

        let out = world.take_zone_out(zone(1));
        world.forget_zone(out);
        assert_asleep(&world, sleeping, false, "forgotten");
        assert_asleep(&world, &never, false, "forgotten");
    }
}

/// Let go of rather than forgotten, a zone keeps its ids: that is what being asleep is.
#[test]
fn an_id_asleep_is_given_to_no_one() {
    let Town {
        mut world, first, ..
    } = town(8);
    drop(world.take_zone_out(zone(1)));
    for round in 0..3 {
        assert_none_is_given(&mut world, &first, 40);
        world.release_unspent();
        maintain(&mut world, 1);
        assert_asleep(&world, &first, true, &format!("round {round}"));
    }
    let sheet = world.lay_sheet();
    assert_none_is_given(&mut world, &first, 20);
    wipe(&mut world, sheet);
    assert_asleep(&world, &first, true, "gone back");
    assert_none_is_given(&mut world, &first, 20);
}

/// Laid as the zone is out, a sheet has it asleep; laid as it is there, alive.
#[test]
fn a_world_gone_back_has_the_sleepers_it_had() {
    let Town {
        mut world, first, ..
    } = town(8);
    let lower = world.lay_sheet();
    let out = world.take_zone_out(zone(1));
    let upper = world.lay_sheet();
    put_in(&mut world, out);
    assert!(world.despawn(first[0]));
    wipe(&mut world, upper);
    assert_asleep(&world, &first, true, "the upper one");
    assert_none_is_given(&mut world, &first, 20);

    assert_eq!(world.press_sheet(), Some(upper));
    wipe(&mut world, lower);

    assert_asleep(&world, &first, false, "the lower one");
    assert!(first.iter().all(|one| world.contains(*one)));
}

#[test]
fn an_entity_is_known_by_its_identity_alive_or_asleep() {
    let Town {
        mut world,
        game,
        first,
        ..
    } = town(8);
    let ids = [game[0], first[0], first[1]].map(|one| world.persistent_id(one));
    let [here, away, dead] = ids.map(|id| id.expect("alive"));
    assert!(world.despawn(first[1]));

    let known = |world: &World| [here, away, dead].map(|id| world.known_as(id));
    assert_eq!(known(&world), [Some(game[0]), Some(first[0]), None]);
    let out = world.take_zone_out(zone(1));
    assert_eq!(known(&world), [Some(game[0]), Some(first[0]), None]);
    assert_eq!(world.entity_with_id(away), None, "it is not alive");
    world.forget_zone(out);
    assert_eq!(known(&world), [Some(game[0]), None, None]);
    assert_eq!(world.known_as(PersistentId::authored(4242)), None);
}

/// Given to another, the identity of one asleep is that one's, as when a zone's opening brings an
/// entity known by it.
#[test]
fn an_identity_taken_from_a_sleeper_is_the_takers() {
    let Town {
        mut world, first, ..
    } = town(8);
    let id = world.persistent_id(first[0]).expect("alive");
    drop(world.take_zone_out(zone(1)));
    let taker = world.spawn(());
    world.set_persistent_id(taker, id);

    assert_eq!(world.known_as(id), Some(taker));
    assert_eq!(world.directory().entity(id), Some(taker));
    assert!(world.is_asleep(first[0]), "its id is kept all the same");
}

#[test]
fn a_directory_says_who_everyone_was_as_it_was_taken() {
    let Town {
        mut world,
        game,
        first,
        second,
        ..
    } = town(8);
    let ids: Vec<PersistentId> = (first.iter())
        .map(|one| world.persistent_id(*one).expect("alive"))
        .collect();
    drop(world.take_zone_out(zone(1)));
    let gone = world.spawn(());
    let gone_id = world.persistent_id(gone).expect("alive");
    assert!(world.despawn(gone));
    let unasked = world.spawn(());

    let directory = world.directory();

    for (entity, id) in first.iter().zip(&ids) {
        assert_eq!(directory.entity(*id), Some(*entity), "asleep");
        assert_eq!(directory.id_of(*entity), Some(*id), "asleep");
    }
    let given = directory.id_of(unasked).expect("it is given one");
    assert_eq!(world.persistent_id(unasked), Some(given));
    for entity in [&game[..], &second, &[unasked]].concat() {
        let id = world.persistent_id(entity).expect("alive");
        assert_eq!(directory.id_of(entity), Some(id), "{entity:?}");
        assert_eq!(directory.entity(id), Some(entity), "{entity:?}");
    }
    assert_eq!(
        (directory.id_of(gone), directory.entity(gone_id)),
        (None, None)
    );
    let nowhere = world.nowhere_entity().expect("reserved from the start");
    assert_eq!(directory.id_of(nowhere), None);

    // What becomes of the world since is not told.
    let kept = directory.clone();
    let known = world.persistent_id(game[4]).expect("alive");
    assert!(world.despawn(game[4]));
    let since = world.spawn(());
    let since_id = world.persistent_id(since).expect("alive");
    for directory in [&directory, &kept] {
        assert_eq!(directory.entity(known), Some(game[4]));
        assert_eq!(directory.id_of(game[4]), Some(known));
        assert_eq!(
            (directory.id_of(since), directory.entity(since_id)),
            (None, None)
        );
    }
}

#[test]
fn the_default_directory_knows_no_one() {
    let mut world = World::new();
    let entity = world.spawn(());
    let id = world.persistent_id(entity).expect("alive");
    let directory = EntityDirectory::default();
    assert_eq!(
        (directory.entity(id), directory.id_of(entity)),
        (None, None)
    );
}

/// By the name a level would bring it under, and by its own.
#[test]
fn a_traveller_is_known_by_its_name_too() {
    let mut world = World::new();
    let player = world.spawn(Traveller {
        name: "player".to_owned(),
    });
    let own = world.persistent_id(player).expect("alive");
    let named = PersistentId::named("traveller:player");
    assert_ne!(own, named);

    let directory = world.directory();
    for id in [own, named] {
        assert_eq!(world.known_as(id), Some(player));
        assert_eq!(directory.entity(id), Some(player));
    }
    let id = directory.id_of(player).expect("it is known");
    assert_eq!(directory.entity(id), Some(player), "both ways");

    assert!(world.despawn(player));
    assert_eq!([own, named].map(|id| world.known_as(id)), [None; 2]);
}
