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

//! Imprints the game laid, then changed, took apart, destroyed or lost the stamp of: nothing under
//! the bodies of the files changed.

use khora_core::ecs::PersistentId;

use super::*;
use crate::ecs::Dormant;
use crate::scene::detach_imprint;

/// Lays the stamp `path` in the zone of number `n` of `game`, in none for 0.
#[track_caller]
fn lay(game: &mut Game, path: &str, n: u64) -> EntityId {
    game.world.set_active_zone((n > 0).then(|| zone(n)));
    let laid = lay_stamp(&mut game.world, asset(path), &game.files).expect("it is laid");
    game.world.set_active_zone(None);
    laid
}

/// Leaves zone 3 of `game`, open, every body asleep, then fails if a body is awake once it is
/// saved and loaded over the same files without `without`, zone 3 opened, two times over.
#[track_caller]
fn assert_sleeps_on(mut game: Game, without: &[&str], what: &str) {
    for time in 1..=2 {
        game.settle();
        game.leave(3);
        let files = game.files.clone();

        game = Game::load(&game.save(), &files, without);

        assert_eq!(game.asleep(), ALL_ASLEEP, "{what}, load {time}");
        game.open(3);
        assert!(game.is_asleep(3), "{what}, zone 3, load {time}");
    }
}

/// Returns the files, without a rack in any level then with one in the levels of three places.
fn files_without_racks_and_with() -> [Files; 2] {
    let with = [HOUSE, level_of(1), level_of(3)];
    let with = with.into_iter();
    [
        Files::new(),
        with.fold(Files::new(), |files, path| files.with_a_rack_in(path)),
    ]
}

/// What a game does of a rack and of a shelf it laid.
type Deed = fn(&mut Game, [EntityId; 2]);

const DEEDS: [(&str, Deed); 4] = [
    ("left as laid", |_, _| ()),
    ("changed", |game, [rack, shelf]| {
        assert!(game.world.set_component(rack, Name::new("Mine")));
        assert!(game.world.set_component(shelf, placed(9.0)));
    }),
    ("detached", |game, laid| {
        for one in laid {
            detach_imprint(&mut game.world, one);
        }
    }),
    ("destroyed", |game, laid| {
        for one in laid {
            game.world.despawn_subtree(one);
        }
    }),
];

/// **What the game does of an imprint wakes no one**, in each place, its stamp linked by a level
/// or not, and held by another one too.
#[test]
fn an_imprint_changed_or_taken_apart_wakes_no_one() {
    for files in files_without_racks_and_with() {
        for (what, deed) in DEEDS {
            for n in [0, 1, 3] {
                let mut game = Game::start(&files);
                game.open(3);
                let laid = [RACK, SHELF].map(|path| lay(&mut game, path, n));

                deed(&mut game, laid);

                assert_sleeps_on(game, &[], &format!("{what} in place {n}"));
            }
        }
    }
}

/// Destroys what sleeps in `game` for lack of a stamp, but those that keep what a level lacks.
fn destroy_the_dormant(game: &mut Game) {
    let keeper = PersistentId::named("keeper of what is missing");
    let keepers = [1, 2, 3].map(|n| PersistentId::within(zone(n).as_id(), keeper));
    let everyone: Vec<EntityId> = game.world.iter_entities().collect();
    for one in everyone {
        let is_keeper = |id| id == keeper || keepers.contains(&id);
        if game.world.get::<Dormant>(one).is_some()
            && !game.world.persistent_id(one).is_some_and(is_keeper)
        {
            game.world.despawn(one);
        }
    }
}

/// **A game that goes on without a stamp wakes no one each time it is loaded**, what sleeps for
/// lack of it kept or destroyed.
#[test]
fn a_dormant_imprint_kept_or_destroyed_wakes_no_one() {
    for files in files_without_racks_and_with() {
        for gone in [RACK, SHELF] {
            for is_destroyed in [false, true] {
                let mut game = Game::start(&files);
                game.open(3);
                for (path, n) in [(RACK, 0), (SHELF, 1), (RACK, 3)] {
                    lay(&mut game, path, n);
                }
                game.leave(3);
                let save = game.save();
                let mut game = Game::load(&save, &files.lacking(gone), &[gone]);
                game.open(3);

                if is_destroyed {
                    destroy_the_dormant(&mut game);
                }

                let what = format!("without {gone}, destroyed: {is_destroyed}");
                assert_sleeps_on(game, &[gone], &what);
            }
        }
    }
}

/// **An imprint written whole, its stamp gone while the game runs, wakes no one.**
#[test]
fn an_imprint_whose_stamp_is_gone_as_it_is_saved_wakes_no_one() {
    let mut game = Game::start(&Files::new());
    game.open(3);
    for n in [0, 1, 3] {
        lay(&mut game, RACK, n);
    }

    game.files = game.files.lacking(RACK);

    assert_sleeps_on(game, &[], "written whole");
}
