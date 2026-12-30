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

//! A value of the world that names an entity of a zone left: a key and its door.

use super::*;
use crate::ecs::{Children, Parent};

/// **A key opens its door again**, time after time: each entity of the zone comes back under
/// the id it had, the level's own and those made there, with what it held.
#[test]
fn a_key_opens_its_door_again() {
    let mut trip = Trip::default();
    let [key, lamp] = ["Key", "Lamp"].map(|name| trip.make(name));
    assert_eq!(trip.open(zone(1), &doors(3), None), []);
    trip.world.set_active_zone(Some(zone(1)));
    let cabin = trip.make("Cabin");
    trip.world.set_active_zone(None);
    let doors_there = [1, 2, 3].map(|n| trip.at(zone(1), n));
    trip.point(key, doors_there[1]);
    trip.point(lamp, cabin);

    for round in 0..4 {
        let context = format!("round {round}");
        let x = 10.0 * (round + 1) as f32;
        trip.walk(doors_there[1], x);
        trip.walk(cabin, -x);
        let sheet = trip.leave(zone(1), &doors(3));
        if round % 2 == 0 {
            sheet.write().expect("it is written");
        }
        assert!(
            !trip.world.contains(doors_there[1]),
            "{context}: it is away"
        );
        assert_eq!(trip.named_by(key), Some(doors_there[1]), "{context}");

        assert_eq!(trip.open(zone(1), &doors(3), Some(&sheet)), [], "{context}");

        let again = [1, 2, 3].map(|n| trip.at(zone(1), n));
        assert_eq!(again, doors_there, "{context}: under the ids they had");
        assert_eq!(trip.called("Cabin"), [cabin], "{context}");
        assert_eq!(
            [key, lamp].map(|one| trip.named_by(one)),
            [doors_there[1], cabin].map(Some)
        );
        assert_eq!([doors_there[1], cabin].map(|one| trip.x(one)), [x, -x]);
        assert_eq!(trip.x(doors_there[0]), 1.0, "{context}: as the level says");
        assert_eq!(trip.world.zone_of(cabin), Some(zone(1)), "{context}");
        assert_eq!(trip.world.entity_count(), 6, "{context}");
    }
}

/// **A door away is asleep**: neither alive nor dead, whether its zone is held whole or
/// written; one destroyed before the zone was left is dead.
#[test]
fn a_door_away_is_asleep() {
    let mut trip = Trip::default();
    let key = trip.make("Key");
    trip.open(zone(1), &doors(3), None);
    let [door, broken, last] = [1, 2, 3].map(|n| trip.at(zone(1), n));
    assert!(trip.world.despawn(broken));
    assert!(!trip.world.is_asleep(door), "it is there");

    let gone = trip.world.take_zone_out(zone(1));
    let asleep = [key, door, broken, last].map(|one| trip.world.is_asleep(one));
    assert_eq!(asleep, [false, true, false, true], "held whole");
    trip.world.put_zone_in(gone).expect("nothing changed");
    let sheet = trip.leave(zone(1), &doors(3));
    for written in [false, true] {
        if written {
            sheet.write().expect("it is written");
        }
        let asleep = [key, door, broken, last].map(|one| trip.world.is_asleep(one));
        assert_eq!(asleep, [false, true, false, true], "written: {written}");
        assert!(!trip.world.contains(door) && trip.world.get::<Name>(door).is_none());
        let known = [1, 2].map(|n| trip.world.known_as(known_in(zone(1), n)));
        assert_eq!(known, [Some(door), None], "written: {written}");
    }

    trip.open(zone(1), &doors(3), Some(&sheet));

    assert!(trip.world.contains(door) && !trip.world.is_asleep(door));
    trip.assert_dead(broken, "destroyed there");
}

/// **What is written of a door away finds it too**: a key copied, or cut, while it sleeps.
#[test]
fn a_reference_copied_while_asleep() {
    let mut trip = Trip::default();
    let [key, copy] = ["Key", "Copy"].map(|name| trip.make(name));
    trip.open(zone(1), &doors(2), None);
    let door = trip.at(zone(1), 2);
    trip.point(key, door);
    let sheet = trip.leave(zone(1), &doors(2));

    let lock = trip.world.clone_component::<ZoneLock>(key).expect("held");
    assert!(trip.world.set_component(copy, lock));
    let cut = trip.world.spawn((Name::new("Cut"), lock));
    assert!(trip.world.despawn(key));
    trip.open(zone(1), &doors(2), Some(&sheet));

    let named = [copy, cut].map(|one| trip.named_by(one));
    assert_eq!(named, [Some(trip.at(zone(1), 2)); 2]);
    assert_eq!(named, [Some(door); 2]);
}

/// **A tree comes back hung as it was**, each entity under its id: the hierarchy is bound to
/// those ids too.
#[test]
fn a_tree_of_a_zone_left_comes_back_hung_as_it_was() {
    let mut trip = Trip::default();
    trip.open(zone(1), &doors(3), None);
    let [frame, door, handle] = [1, 2, 3].map(|n| trip.at(zone(1), n));
    assert!(trip.world.set_parent(door, Some(frame)));
    assert!(trip.world.set_parent(handle, Some(door)));
    let sheet = trip.leave(zone(1), &doors(3));

    trip.open(zone(1), &doors(3), Some(&sheet));

    let parents = [door, handle].map(|one| trip.world.get::<Parent>(one).copied());
    assert_eq!(parents, [Some(Parent(frame)), Some(Parent(door))]);
    assert_eq!(
        [frame, door].map(|one| trip.children(one)),
        [[door], [handle]]
    );
    assert!(trip
        .world
        .get::<Children>(handle)
        .is_none_or(|under| under.0.is_empty()));
}

/// The doors without the second, which their author took out.
fn without_the_second() -> SceneRecord {
    edited(&doors(3), |world| {
        let second = at(world, 2);
        assert!(world.despawn(second));
    })
}

/// **A door its author took out is dead**: the key that named it names no one, not even
/// whoever is made later at its index.
#[test]
fn a_patch_removed_the_door() {
    let mut trip = Trip::default();
    let key = trip.make("Key");
    trip.open(zone(1), &doors(3), None);
    let [first, door, third] = [1, 2, 3].map(|n| trip.at(zone(1), n));
    trip.point(key, door);
    let sheet = trip.leave(zone(1), &doors(3));

    trip.open(zone(1), &without_the_second(), Some(&sheet));

    assert_eq!([1, 3].map(|n| trip.at(zone(1), n)), [first, third]);
    trip.assert_dead(door, "taken out");
    assert_eq!(trip.world.known_as(known_in(zone(1), 2)), None);
    let made: Vec<EntityId> = (0..100).map(|_| trip.world.spawn(())).collect();
    assert!(!made.contains(&door), "its id is no one's");
    assert!(
        made.iter().any(|one| one.index == door.index),
        "its index serves again"
    );
    trip.assert_names_no_one(key, "many spawns later");
}

/// **A zone left that named the door is told it is dead**, once it is read.
#[test]
fn a_zone_left_that_named_a_door_taken_out_says_so() {
    let mut trip = Trip::default();
    for n in [1, 2] {
        trip.open(zone(n), &doors(3), None);
    }
    let (door, guard) = (trip.at(zone(1), 2), trip.at(zone(2), 1));
    trip.point(guard, door);
    let [first, second] = [1, 2].map(|n| trip.leave(zone(n), &doors(3)));
    trip.open(zone(1), &without_the_second(), Some(&first));

    let said = trip.open(zone(2), &doors(3), Some(&second));

    assert_says_dead(&said, known_in(zone(2), 1));
    assert_eq!(trip.at(zone(2), 1), guard);
    trip.assert_names_no_one(guard, "taken out");
}
