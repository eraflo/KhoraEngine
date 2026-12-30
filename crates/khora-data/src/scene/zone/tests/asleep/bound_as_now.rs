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

//! Whether what an opening bound outside itself still says the same as it lands.

use super::*;

/// A game whose zone 1, left, has a guard aiming at `target`; and that zone's sheet.
fn left_aiming(trip: &mut Trip, target: EntityId) -> ZoneSheet {
    trip.open(zone(1), &doors(2), None);
    let guard = trip.at(zone(1), 1);
    trip.point(guard, target);
    trip.leave(zone(1), &doors(2))
}

#[track_caller]
fn read(trip: &mut Trip, sheet: &ZoneSheet) -> Prepared {
    let read = trip.try_prepare(zone(1), &doors(2), Some(sheet));
    let (prepared, _) = read.unwrap_or_else(|failed| panic!("the zone reads: {failed}"));
    prepared
}

/// **An opening binds as now until whom it names is destroyed**, whatever becomes of others.
#[test]
fn an_opening_no_longer_binds_once_its_target_is_destroyed() {
    let mut trip = Trip::default();
    let [target, other] = ["Target", "Other"].map(|name| trip.make(name));
    let sheet = left_aiming(&mut trip, target);
    let prepared = read(&mut trip, &sheet);
    assert!(prepared.binds_as_now(&trip.world));
    assert!(trip.world.despawn(other));
    trip.make("Newcomer");
    trip.walk(target, 5.0);
    assert!(prepared.binds_as_now(&trip.world), "nobody it names moved");

    assert!(trip.world.despawn(target));

    assert!(!prepared.binds_as_now(&trip.world));
    prepared.abandon(&mut trip.world);
    let again = read(&mut trip, &sheet);
    assert!(
        again.binds_as_now(&trip.world),
        "read again, it names no one"
    );
    again.abandon(&mut trip.world);
}

/// **It binds as now while whom it names falls asleep or wakes**: it is the same entity.
#[test]
fn an_opening_binds_as_now_while_its_target_sleeps_or_wakes() {
    let mut trip = Trip::default();
    trip.open(zone(2), &doors(2), None);
    let door = trip.at(zone(2), 1);
    let sheet = left_aiming(&mut trip, door);
    let read_awake = read(&mut trip, &sheet);

    let elsewhere = trip.leave(zone(2), &doors(2));

    assert!(read_awake.binds_as_now(&trip.world), "asleep since");
    let read_asleep = read(&mut trip, &sheet);
    trip.open(zone(2), &doors(2), Some(&elsewhere));
    assert!(read_asleep.binds_as_now(&trip.world), "awake since");
    for prepared in [read_awake, read_asleep] {
        prepared.abandon(&mut trip.world);
    }
}

/// **It binds as now until someone answers to a name that was no one's.**
#[test]
fn an_opening_no_longer_binds_once_a_name_is_answered_to() {
    let mut trip = Trip::default();
    let player = PersistentId::named("traveller:player");
    let level = edited(&doors(2), |world| {
        let [guard, player] = [1, 2].map(|n| at(world, n));
        make_traveller(world, player, "player");
        let lock = ZoneLock { key: Some(player) };
        assert!(world.set_component(guard, lock));
    });
    trip.had.insert(player);
    let read = trip.try_prepare(zone(1), &level, None);
    let (prepared, _) = read.expect("the level reads");
    assert!(prepared.binds_as_now(&trip.world), "no player yet");

    let own = trip.make("Own");
    make_traveller(&mut trip.world, own, "player");

    assert!(!prepared.binds_as_now(&trip.world));
    prepared.abandon(&mut trip.world);
}

/// **An opening that names no one outside binds whatever happens.**
#[test]
fn an_opening_that_names_no_one_outside_always_binds() {
    let mut trip = Trip::default();
    let other = trip.make("Other");
    let read = trip.try_prepare(zone(1), &doors(2), None);
    let (prepared, _) = read.expect("the level reads");

    assert!(trip.world.despawn(other));
    trip.make("Newcomer");

    assert!(prepared.binds_as_now(&trip.world));
    prepared.abandon(&mut trip.world);
}
