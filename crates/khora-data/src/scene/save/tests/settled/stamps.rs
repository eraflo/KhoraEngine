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

//! Bodies saved asleep, the stamps under them changed since, or gone.

use super::*;

/// Lays a rack in the zone of number `n` of `game`, in none for 0, as play does.
#[track_caller]
fn lay_a_rack(game: &mut Game, n: u64) {
    let place = (n > 0).then(|| zone(n));
    game.world.set_active_zone(place);
    let rack = lay_stamp(&mut game.world, asset(RACK), &game.files).expect("it is laid");
    game.world.set_active_zone(None);
    assert_eq!(game.world.zone_of(rack), place);
}

/// Returns a save of a game that laid a rack in the zone of number `n`, in none for 0.
#[track_caller]
fn with_a_rack_laid_in(files: &Files, n: u64) -> SceneFile {
    let mut game = Game::start(files);
    lay_a_rack(&mut game, n);
    let save = game.save();
    let read = SaveFile::read(&save).expect("it reads");
    let key = if n == 0 {
        SheetKey::Game
    } else {
        SheetKey::Zone(zone(n))
    };
    assert_eq!(sheet(&read, key).imprints.len(), 1, "it links to the stamp");
    save
}

/// The files each case starts from, a save over them, and what it is.
fn games_with_a_rack() -> Vec<(Files, SceneFile, String)> {
    let mut games = Vec::new();
    for path in [HOUSE, level_of(1)] {
        let files = Files::new().with_a_rack_in(path);
        let save = Game::start(&files).save();
        games.push((files, save, format!("a rack of {path}")));
    }
    for n in [0, 1] {
        let files = Files::new();
        let save = with_a_rack_laid_in(&files, n);
        games.push((files, save, format!("a rack laid by the game in place {n}")));
    }
    games
}

/// **Bodies stay asleep while no stamp under them changed**, whoever laid it; one that nothing
/// of the game links to may change.
#[test]
fn bodies_stay_asleep_over_the_same_stamps() {
    for (files, save, what) in games_with_a_rack() {
        assert_eq!(
            Game::load(&save, &files, &[]).asleep(),
            ALL_ASLEEP,
            "{what}"
        );

        let files = files.renaming(SPARE, 1);
        let game = Game::load(&save, &files, &[]);
        assert_eq!(game.asleep(), ALL_ASLEEP, "{what}, another stamp changed");
    }
}

/// **A stamp changed wakes every body that loads**, whether a level or the game laid it, and one
/// held by another stamp as well.
#[test]
fn a_stamp_changed_wakes_the_bodies() {
    for (files, save, what) in games_with_a_rack() {
        for path in [RACK, SHELF] {
            let game = Game::load(&save, &files.renaming(path, 1), &[]);

            assert_eq!(game.asleep(), ALL_AWAKE, "{what}, {path} changed");
        }
    }
}

/// **A stamp a zone left stands on wakes its own bodies**, once it opens.
#[test]
fn a_stamp_under_a_zone_left_wakes_its_own_bodies_alone() {
    let files = Files::new().with_a_rack_in(level_of(3));
    let save = Game::start(&files).save();
    for path in [RACK, SHELF] {
        let mut game = Game::load(&save, &files.renaming(path, 1), &[]);

        assert_eq!(game.asleep(), ALL_ASLEEP, "{path} changed");
        game.open(3);
        assert!(!game.is_asleep(3), "asleep in zone 3, {path} changed");
    }
}

/// **A stamp gone without wakes the bodies, once**: saved and loaded again without it they stay
/// asleep, and wake again the day it is back.
#[test]
fn bodies_wake_when_a_stamp_goes_and_when_it_comes_back() {
    for (files, save, what) in games_with_a_rack() {
        for path in [RACK, SHELF] {
            let what = format!("{what}, {path} gone");
            let lacking = files.lacking(path);
            let mut game = Game::load(&save, &lacking, &[path]);
            assert_eq!(game.asleep(), ALL_AWAKE, "{what}");
            game.settle();

            let since = game.save();

            let again = Game::load(&since, &lacking, &[path]);
            assert_eq!(again.asleep(), ALL_ASLEEP, "{what}, as it was saved");
            let back = Game::load(&since, &files, &[]);
            assert_eq!(back.asleep(), ALL_AWAKE, "{what}, then back");
        }
    }
}

/// **A zone left opens awake without a stamp it had, and asleep once left without it.**
#[test]
fn a_zone_left_wakes_when_a_stamp_goes_and_settles_without_it() {
    let files = Files::new().with_a_rack_in(level_of(3));
    let save = Game::start(&files).save();
    let mut game = Game::load(&save, &files.lacking(RACK), &[RACK]);
    assert_eq!(game.asleep(), ALL_ASLEEP, "no rack is under them");

    game.open(3);

    assert!(!game.is_asleep(3), "asleep, the rack gone");
    game.settle();
    game.leave(3);
    game.open(3);
    assert!(
        game.is_asleep(3),
        "awake, nothing changed since it was left"
    );
}
