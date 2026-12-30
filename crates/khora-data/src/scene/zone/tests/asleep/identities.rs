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

//! What an entity is known by while a zone is away: an identity a load would take, and a
//! traveller's name it lost.

use super::*;
use crate::scene::{apply, SleepSweep};

/// Adds `scene` to `world` as a load that keeps its identities does, and returns its entity.
#[track_caller]
fn add(world: &mut World, scene: &SceneRecord) -> EntityId {
    let added = apply(world, scene, Identity::Keep).expect("the scene is added");
    let [(_, entity)] = added.entities.as_slice() else {
        panic!("one entity is added, not {:?}", added.entities);
    };
    *entity
}

/// **A scene added again leaves a sleeper its identity**, as it leaves one alive its own: what
/// names the first finds the first, never the second.
#[test]
fn a_scene_added_again_takes_no_identity_from_a_sleeper() {
    let chest = level(|world| {
        put(world, 70, "Chest", 1.0);
    });
    let mut trip = Trip::default();
    let key = trip.make("Key");
    for here in [1, 2] {
        trip.open(zone(here), &doors(1), None);
    }
    trip.world.set_active_zone(Some(zone(1)));
    let first = add(&mut trip.world, &chest);
    trip.world.set_active_zone(None);
    let guard = trip.at(zone(2), 1);
    trip.point(key, first);
    trip.point(guard, first);
    let guarded = trip.leave(zone(2), &doors(1));
    let sheet = trip.leave(zone(1), &doors(1));

    let second = add(&mut trip.world, &chest);
    assert_ne!(first, second);
    trip.open(zone(2), &doors(1), Some(&guarded));
    assert_eq!(trip.named_by(guard), Some(first), "the zone's guard");
    trip.open(zone(1), &doors(1), Some(&sheet));

    assert!(trip.world.contains(first), "the game's key names it");
    assert_eq!(trip.called("Chest").len(), 2);
}

/// Opens a zone whose door names a traveller of the game, leaves it, does `meanwhile` to the
/// traveller, and fails unless the door names it once the zone is back.
#[track_caller]
fn assert_still_named(meanwhile: impl FnOnce(&mut World, EntityId)) {
    let mut trip = Trip::default();
    let mate = trip.make("Mate");
    make_traveller(&mut trip.world, mate, "mate");
    trip.open(zone(1), &doors(1), None);
    let door = trip.at(zone(1), 1);
    trip.point(door, mate);
    let sheet = trip.leave(zone(1), &doors(1));

    meanwhile(&mut trip.world, mate);
    let said = trip.open(zone(1), &doors(1), Some(&sheet));

    assert!(trip.world.contains(mate));
    assert_eq!((trip.named_by(door), said), (Some(mate), Vec::new()));
}

/// **A guard finds a companion who travels no more**: it lives, as the entity it was.
#[test]
fn a_guard_finds_one_who_travels_no_more() {
    assert_still_named(|world, mate| {
        let left = world.remove_component::<Traveller>(mate);
        left.expect("it was one");
    });
}

/// **A guard finds a companion called otherwise since**: it lives, as the entity it was.
#[test]
fn a_guard_finds_a_traveller_renamed_since() {
    assert_still_named(|world, mate| {
        let name = "captain".to_owned();
        assert!(world.set_component(mate, Traveller { name }));
    });
}

/// **A guard finds its companion, not whoever took the name since**, each time they trade names.
#[test]
fn a_guard_finds_its_companion_though_another_took_the_name() {
    let mut trip = Trip::default();
    let names = ["mate", "captain"];
    let both = names.map(|name| {
        let one = trip.make(name);
        make_traveller(&mut trip.world, one, name);
        one
    });
    trip.open(zone(1), &doors(1), None);
    let door = trip.at(zone(1), 1);
    trip.point(door, both[0]);
    for round in 0..3 {
        let sheet = trip.leave(zone(1), &doors(1));
        for (one, at) in both.into_iter().zip([round + 1, round]) {
            let name = names[at % 2].to_owned();
            assert!(trip.world.set_component(one, Traveller { name }));
        }
        let said = trip.open(zone(1), &doors(1), Some(&sheet));
        let found = (trip.named_by(door), said);
        assert_eq!(found, (Some(both[0]), Vec::new()), "round {round}");
    }
}

/// **A companion who settled in a zone left since is named still**: a search keeps its id for the
/// guard of another zone.
#[test]
fn a_search_keeps_a_companion_settled_in_a_zone_left() {
    let mut trip = Trip::default();
    let mate = trip.make("Mate");
    make_traveller(&mut trip.world, mate, "mate");
    for here in [1, 2] {
        trip.open(zone(here), &doors(1), None);
    }
    let door = trip.at(zone(1), 1);
    trip.point(door, mate);
    let guarded = Arc::new(trip.leave(zone(1), &doors(1)));
    let left = trip.world.remove_component::<Traveller>(mate);
    left.expect("it was one");
    assert!(trip.world.move_to_zone(mate, Some(zone(2))));
    let home = Arc::new(trip.leave(zone(2), &doors(1)));

    let search = SleepSweep::of(&mut trip.world, vec![guarded.clone(), home.clone()]);
    search.run();
    assert_eq!(search.give_back(&mut trip.world), 2, "the two doors");
    assert!(trip.world.is_asleep(mate));

    trip.open(zone(1), &doors(1), Some(&guarded));
    trip.open(zone(2), &doors(1), Some(&home));
    let door = trip.at(zone(1), 1);
    assert_eq!(trip.named_by(door), Some(mate));
    assert!(trip.world.contains(mate));
}
