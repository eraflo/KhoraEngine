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

//! A value of a zone left that names an entity outside it: a guard and its target.

use super::*;

/// **A guard finds whom it aimed at**: a player, one the game made and one nobody ever asked
/// the identity of.
#[test]
fn a_guard_finds_the_player_again() {
    for written in [false, true] {
        let mut trip = Trip::default();
        let [player, known, unasked] = ["Player", "Known", "Unasked"].map(|name| trip.make(name));
        make_traveller(&mut trip.world, player, "player");
        trip.world.persistent_id(known).expect("alive");
        trip.open(zone(1), &doors(3), None);
        trip.world.set_active_zone(Some(zone(1)));
        let hired = trip.make("Hired");
        trip.world.set_active_zone(None);
        let [a, b, c] = [1, 2, 3].map(|n| trip.at(zone(1), n));
        let guards = [a, b, c, hired];
        let targets = [player, known, unasked, player];
        for (guard, target) in guards.into_iter().zip(targets) {
            trip.point(guard, target);
        }

        let sheet = trip.leave(zone(1), &doors(3));
        if written {
            sheet.write().expect("it is written");
        }
        assert_eq!(trip.open(zone(1), &doors(3), Some(&sheet)), []);

        assert_eq!(trip.called("Hired"), [hired]);
        let named = guards.map(|guard| trip.named_by(guard));
        assert_eq!(named, targets.map(Some), "written: {written}");
    }
}

/// **A target destroyed while the guard was away reads as no one**, and is told.
#[test]
fn a_target_destroyed_meanwhile_reads_as_no_one() {
    for written in [false, true] {
        let mut trip = Trip::default();
        let [target, other] = ["Target", "Other"].map(|name| trip.make(name));
        trip.open(zone(1), &doors(2), None);
        let [guard, spared] = [1, 2].map(|n| trip.at(zone(1), n));
        trip.point(guard, target);
        trip.point(spared, other);
        let sheet = trip.leave(zone(1), &doors(2));
        if written {
            sheet.write().expect("it is written");
        }
        assert!(trip.world.despawn(target));

        let said = trip.open(zone(1), &doors(2), Some(&sheet));

        assert_says_dead(&said, known_in(zone(1), 1));
        assert_eq!([1, 2].map(|n| trip.at(zone(1), n)), [guard, spared]);
        assert_eq!(trip.named_by(spared), Some(other));
        for _ in 0..50 {
            trip.world.spawn(());
        }
        trip.assert_names_no_one(guard, "many spawns later");
    }
}

/// **A sheet says whom its values name elsewhere**, and not those of its own zone.
#[test]
fn a_sheet_says_whom_it_names_elsewhere() {
    let mut trip = Trip::default();
    let target = trip.make("Target");
    trip.make("Nobody's");
    for n in [1, 2] {
        trip.open(zone(n), &doors(3), None);
    }
    let away = trip.at(zone(1), 3);
    drop(trip.leave(zone(1), &doors(3)));
    let [first, second, third] = [1, 2, 3].map(|n| trip.at(zone(2), n));
    for (guard, whom) in [(first, target), (second, away), (third, first)] {
        trip.point(guard, whom);
    }

    let sheet = trip.leave(zone(2), &doors(3));
    sheet.write().expect("it is written");

    let mut elsewhere = sheet.elsewhere();
    elsewhere.sort_unstable();
    let target = trip.world.persistent_id(target).expect("alive");
    let mut expected = [target, known_in(zone(1), 3)];
    expected.sort_unstable();
    assert_eq!(elsewhere, expected);
}

/// **A sheet that names no one says so.**
#[test]
fn a_sheet_that_names_no_one_elsewhere_says_none() {
    let mut trip = Trip::default();
    trip.make("Nobody's");
    trip.open(zone(1), &doors(3), None);
    let sheet = trip.leave(zone(1), &doors(3));

    sheet.write().expect("it is written");

    assert_eq!(sheet.elsewhere(), []);
}
