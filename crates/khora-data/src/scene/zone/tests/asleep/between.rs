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

//! Two zones left that name each other.

use super::*;

/// Two zones whose first doors name each other, both left; and those two doors.
fn left_facing_each_other() -> (Trip, [EntityId; 2], [ZoneSheet; 2]) {
    let mut trip = Trip::default();
    for n in [1, 2] {
        trip.open(zone(n), &doors(2), None);
    }
    let facing = [1, 2].map(|n| trip.at(zone(n), 1));
    trip.point(facing[0], facing[1]);
    trip.point(facing[1], facing[0]);
    let sheets = [1, 2].map(|n| trip.leave(zone(n), &doors(2)));
    (trip, facing, sheets)
}

/// **Two zones left name each other still**, whichever comes back first: the one still away
/// is named asleep.
#[test]
fn a_reference_between_two_closed_zones() {
    for (order, written) in [
        ([0, 1], false),
        ([1, 0], false),
        ([0, 1], true),
        ([1, 0], true),
    ] {
        let (mut trip, facing, sheets) = left_facing_each_other();
        for sheet in sheets.iter().filter(|_| written) {
            sheet.write().expect("it is written");
        }
        for (step, here) in order.into_iter().enumerate() {
            let context = format!("{order:?}, written: {written}, step {step}");
            let own = zone(here as u64 + 1);
            let said = trip.open(own, &doors(2), Some(&sheets[here]));

            assert_eq!(said, [], "{context}");
            assert_eq!(trip.at(own, 1), facing[here], "{context}");
            let other = facing[1 - here];
            assert_eq!(trip.named_by(facing[here]), Some(other), "{context}");
            assert_eq!(trip.world.is_asleep(other), step == 0, "{context}");
        }
        let named = facing.map(|one| trip.named_by(one));
        assert_eq!(named, [Some(facing[1]), Some(facing[0])]);
    }
}

/// **Both opened at once are bound to each other**, each read while the other was away.
#[test]
fn two_closed_zones_opened_at_once_name_each_other() {
    let (mut trip, facing, sheets) = left_facing_each_other();
    let mut read = |here: usize| {
        let own = zone(here as u64 + 1);
        let read = trip.try_prepare(own, &doors(2), Some(&sheets[here]));
        read.unwrap_or_else(|failed| panic!("zone {here} reads: {failed}"))
    };
    let both = [read(0), read(1)];

    for (prepared, said) in both {
        assert_eq!(said, []);
        assert!(prepared.binds_as_now(&trip.world), "the same entity, awake");
        let applied = prepared.commit(&mut trip.world, Identity::Keep);
        assert_eq!(applied.report.entries, []);
    }

    assert_eq!([1, 2].map(|n| trip.at(zone(n), 1)), facing);
    let named = facing.map(|one| trip.named_by(one));
    assert_eq!(named, [Some(facing[1]), Some(facing[0])]);
}
