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

//! A world that goes back to a sheet has the sleepers it had then: under their ids, whatever
//! became of them since.

use super::*;
use crate::ecs::SheetId;
use crate::scene::SleepSweep;

/// A key whose door sleeps, and a checkpoint laid then.
struct Asleep {
    trip: Trip,
    key: EntityId,
    there: [EntityId; 3],
    sheet: Arc<ZoneSheet>,
    laid: SheetId,
}

impl Asleep {
    fn new() -> Self {
        let mut trip = Trip::default();
        let key = trip.make("Key");
        trip.open(zone(1), &doors(3), None);
        let there = [1, 2, 3].map(|n| trip.at(zone(1), n));
        trip.point(key, there[1]);
        trip.walk(there[1], 10.0);
        let sheet = Arc::new(trip.leave(zone(1), &doors(3)));
        sheet.write().expect("it is written");
        let laid = trip.world.lay_sheet();
        Self {
            trip,
            key,
            there,
            sheet,
            laid,
        }
    }

    /// Opens the zone over what it kept as the checkpoint was laid.
    #[track_caller]
    fn reopen(&mut self) {
        let sheet = Arc::clone(&self.sheet);
        assert_eq!(self.trip.open(zone(1), &doors(3), Some(&sheet)), []);
    }

    #[track_caller]
    fn go_back(&mut self) {
        let wiped = self.trip.world.wipe_sheet().expect("one is laid");
        assert_eq!(wiped.sheet, self.laid);
    }

    /// Fails unless the doors sleep, their ids given to no one, and the key names one.
    #[track_caller]
    fn assert_asleep(&mut self, context: &str) {
        for (n, door) in self.there.into_iter().enumerate() {
            assert!(!self.trip.world.contains(door), "{context}: {door:?} lives");
            assert!(self.trip.world.is_asleep(door), "{context}: {door:?}");
            let known = self.trip.world.known_as(known_in(zone(1), n as u64 + 1));
            assert_eq!(known, Some(door), "{context}: by its name");
        }
        assert_eq!(
            self.trip.named_by(self.key),
            Some(self.there[1]),
            "{context}"
        );
        assert_eq!(
            self.trip.world.entity_count(),
            1,
            "{context}: the key alone"
        );
        let there = self.there;
        self.trip.assert_given_to_no_one(&there, 30, context);
    }

    /// Fails unless the zone, opened again, has its doors under the ids they had.
    #[track_caller]
    fn assert_wakes(&mut self, context: &str) {
        self.reopen();
        let again = [1, 2, 3].map(|n| self.trip.at(zone(1), n));
        assert_eq!(again, self.there, "{context}: awake");
        assert_eq!(
            self.trip.x(self.there[1]),
            10.0,
            "{context}: as it was left"
        );
        assert_eq!(
            self.trip.named_by(self.key),
            Some(self.there[1]),
            "{context}"
        );
    }
}

/// What a game does past its checkpoint, by what it is.
type Since = (&'static str, fn(&mut Asleep));

/// All that may become of a sleeper since: none, or several, of these.
const SINCE: [Since; 7] = [
    ("nothing", |_| {}),
    ("woken", Asleep::reopen),
    ("woken, then destroyed", |game| {
        game.reopen();
        let there = game.there;
        assert!(there.iter().all(|door| game.trip.world.despawn(*door)));
    }),
    ("woken, then left again", |game| {
        game.reopen();
        drop(game.trip.leave(zone(1), &doors(3)));
    }),
    ("given back, named by no one", |game| {
        assert!(game.trip.world.despawn(game.key));
        let sheets = vec![Arc::clone(&game.sheet)];
        let sweep = SleepSweep::of(&mut game.trip.world, sheets);
        sweep.run();
        assert_eq!(sweep.give_back(&mut game.trip.world), 3);
    }),
    ("forgotten, then opened afresh", |game| {
        let sheet = Arc::clone(&game.sheet);
        sheet.forget(&mut game.trip.world);
        game.trip.open(zone(1), &doors(3), None);
    }),
    (
        "woken without the second, whom its author took out",
        |game| {
            let level = edited(&doors(3), |world| {
                let second = at(world, 2);
                assert!(world.despawn(second));
            });
            let sheet = Arc::clone(&game.sheet);
            game.trip.open(zone(1), &level, Some(&sheet));
        },
    ),
];

/// **Going back puts the sleepers back to sleep**: those asleep then are asleep again, whatever
/// became of them since, and a reference to one wakes with it.
#[test]
fn going_back_puts_sleepers_back_to_sleep() {
    for (since, play) in SINCE {
        let mut game = Asleep::new();
        for round in 0..3 {
            let context = format!("{since}, round {round}");
            play(&mut game);
            let there = game.there;
            game.trip
                .assert_given_to_no_one(&there, 30, &format!("{context}: before"));

            game.go_back();
            game.assert_asleep(&context);

            game.go_back();
            game.assert_wakes(&context);
            game.go_back();
        }
    }
}

/// **A checkpoint kept holds no one asleep any more**: a zone forgotten over it gives its ids
/// back as it is kept.
#[test]
fn ids_forgotten_over_a_checkpoint_serve_once_it_is_kept() {
    let mut game = Asleep::new();
    let there = game.there;
    let sheet = Arc::clone(&game.sheet);
    sheet.forget(&mut game.trip.world);
    game.trip
        .assert_given_to_no_one(&there, 30, "the checkpoint holds them");

    assert_eq!(game.trip.world.press_sheet(), Some(game.laid));

    let made: Vec<EntityId> = (0..100).map(|_| game.trip.world.spawn(())).collect();
    for door in there {
        let serves = made.iter().any(|one| one.index == door.index);
        assert!(serves && !made.contains(&door), "the index of {door:?}");
    }
}

/// **Each checkpoint of a stack brings back its own sleepers**: awake over one, asleep over the
/// one below, whatever is done between.
#[test]
fn stacked_checkpoints_each_bring_back_their_sleepers() {
    let mut game = Asleep::new();
    let there = game.there;
    game.reopen();
    game.trip.walk(there[1], 20.0);
    let upper = game.trip.world.lay_sheet();
    for _ in 0..2 {
        let left = game.trip.leave(zone(1), &doors(3));
        left.forget(&mut game.trip.world);
        game.trip
            .assert_given_to_no_one(&there, 30, "both hold them");

        let wiped = game.trip.world.wipe_sheet().expect("two are laid");
        assert_eq!(wiped.sheet, upper);
        assert!(there.iter().all(|door| game.trip.world.contains(*door)));
        assert_eq!(game.trip.x(there[1]), 20.0);
        assert_eq!(game.trip.named_by(game.key), Some(there[1]));
    }
    drop(game.trip.leave(zone(1), &doors(3)));

    assert_eq!(game.trip.world.press_sheet(), Some(upper));
    game.go_back();

    game.assert_asleep("the lower one");
    game.go_back();
    game.assert_wakes("the lower one");
}

/// **A zone alive as a checkpoint was laid is alive once it is gone back to**, though it was
/// left and its ids given back since.
#[test]
fn going_back_wakes_those_alive_then() {
    let mut trip = Trip::default();
    let key = trip.make("Key");
    trip.open(zone(1), &doors(3), None);
    let there = [1, 2, 3].map(|n| trip.at(zone(1), n));
    trip.point(key, there[1]);
    trip.world.lay_sheet();
    let sheet = Arc::new(trip.leave(zone(1), &doors(3)));
    sheet.write().expect("it is written");
    assert!(trip.world.set_component(key, ZoneLock::default()));
    let sweep = SleepSweep::of(&mut trip.world, vec![sheet]);
    sweep.run();
    assert_eq!(sweep.give_back(&mut trip.world), 3);
    trip.assert_given_to_no_one(&there, 30, "the checkpoint holds them");

    trip.world.wipe_sheet().expect("one is laid");

    assert_eq!([1, 2, 3].map(|n| trip.at(zone(1), n)), there);
    assert!(there.iter().all(|door| !trip.world.is_asleep(*door)));
    assert_eq!(trip.named_by(key), Some(there[1]));
}
