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

//! A level opened as a zone: whose its entities are, and what they are known by.

use super::*;
use crate::ecs::{Imprint, Member};
use crate::scene::{capture_world, lay_stamp};

/// A dungeon: a door, 1, opened by the key, 2, that lies in a chest, 3.
fn dungeon() -> SceneRecord {
    level(|world| {
        let door = put(world, 1, "Door", 1.0);
        let key = put(world, 2, "Key", 2.0);
        let chest = put(world, 3, "Chest", 3.0);
        let lock = ZoneLock { key: Some(key) };
        world.add_component(door, lock).expect("new");
        assert!(world.set_parent(key, Some(chest)));
    })
}

/// **A level opened is of its zone**, each entity known within it, on the values it holds.
#[test]
fn a_level_opened_is_of_its_zone_and_known_within_it() {
    let mut trip = Trip::default();
    let mine = trip.world.spawn(Name::new("Mine"));

    assert_eq!(trip.open(zone(1), &dungeon(), None), []);

    let all = [1, 2, 3].map(|n| trip.at(zone(1), n));
    let names = all.map(|one| trip.name(one).expect("named"));
    assert_eq!(names, ["Door", "Key", "Chest"]);
    assert_eq!(all.map(|one| trip.x(one)), [1.0, 2.0, 3.0]);
    assert_eq!(all.map(|one| trip.world.zone_of(one)), [Some(zone(1)); 3]);
    assert_eq!(trip.world.zone_of(mine), None, "what was there stays");
    assert_eq!(trip.world.entity_count(), 4);
    assert!(
        trip.world.entity_with_id(id(1)).is_none(),
        "no zone's entity is known by what the file calls it"
    );
}

/// **One level opened as two zones is two sets of entities**, each bound to its own.
#[test]
fn a_level_opened_twice_binds_each_reference_to_its_own_copy() {
    let mut trip = Trip::default();
    for n in [1, 2] {
        assert_eq!(trip.open(zone(n), &dungeon(), None), [], "no id is taken");
    }

    assert_eq!(trip.world.entity_count(), 6);
    for own in [zone(1), zone(2)] {
        let [door, key, chest] = [1, 2, 3].map(|n| trip.at(own, n));
        let lock = trip.world.get::<ZoneLock>(door);
        assert_eq!(lock, Some(&ZoneLock { key: Some(key) }), "{own:?}");
        assert_eq!(trip.children(chest), [key], "{own:?}");
        assert_eq!(trip.world.zone_of(key), Some(own));
    }
}

/// **The members of an imprint are known within its root**, as anywhere else.
#[test]
fn the_members_of_an_imprint_are_known_within_its_root() {
    let stamp = AssetUUID::new_v5("stamps/lamp.kstamp");
    let lamp = level(|world| {
        let foot = put(world, 1, "Foot", 0.0);
        let bulb = put(world, 2, "Bulb", 1.0);
        assert!(world.set_parent(bulb, Some(foot)));
    });
    let mut trip = Trip {
        stamps: Arc::new(Files(BTreeMap::from([(stamp, lamp)]))),
        ..Trip::default()
    };
    let mut street = World::new();
    let laid = lay_stamp(&mut street, stamp, &*trip.stamps).expect("lays");
    let laid = street.persistent_id(laid).expect("the root lives");
    let whole = capture_world(&street).expect("captures");
    let street = collapse(&whole, &*trip.stamps).expect("collapses");
    assert_eq!(street.imprints.len(), 1, "the level holds a link");

    for n in [1, 2] {
        assert_eq!(trip.open(zone(n), &street, None), []);
    }

    for own in [zone(1), zone(2)] {
        let within = PersistentId::within(own.as_id(), laid);
        let root = trip.known(within);
        let bulb = trip.known(PersistentId::within(within, id(2)));
        let member = trip.world.get::<Member>(bulb).expect("a member");
        assert_eq!((member.root, member.slot), (root, id(2)));
        assert_eq!(trip.world.get::<Imprint>(root), Some(&Imprint { stamp }));
        assert_eq!(trip.children(root), [bulb]);
        assert_eq!(trip.world.zone_of(bulb), Some(own));
    }
}

/// **A level that does not read opens nothing**, and says why.
#[test]
fn a_level_whose_stamp_is_missing_opens_nothing() {
    let stamp = AssetUUID::new_v5("stamps/lost.kstamp");
    let files = Files(BTreeMap::from([(
        stamp,
        level(|world| {
            put(world, 1, "Lost", 0.0);
        }),
    )]));
    let mut street = World::new();
    lay_stamp(&mut street, stamp, &files).expect("lays");
    let whole = capture_world(&street).expect("captures");
    let street = collapse(&whole, &files).expect("collapses");
    let mut trip = Trip::default();

    let refused = trip.try_open(zone(1), &street, None);

    let refused = refused.expect_err("its stamp has no file");
    assert!(refused.message.contains(&stamp.to_string()), "{refused}");
    assert_eq!(trip.world.entity_count(), 0);
    assert!(trip.world.zones().next().is_none());
}
