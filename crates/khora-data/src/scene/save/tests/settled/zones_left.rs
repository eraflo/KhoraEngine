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

//! A zone left with its bodies asleep, opened again in the same game or in a later one.

use super::*;

/// **A zone left in memory finds its bodies asleep over the same level**, whether its sheet was
/// written meanwhile or not.
#[test]
fn a_zone_left_finds_its_bodies_asleep_over_the_same_level() {
    for is_written in [false, true] {
        let mut game = Game::start(&Files::new());
        if is_written {
            let left = &game.zones.closed[&zone(3)];
            left.write().expect("it is written");
        }

        game.open(3);

        assert!(game.is_asleep(3), "written first: {is_written}");
    }
}

/// **A zone left in memory wakes its bodies over a level edited since**, or over a stamp of it;
/// those around it sleep on.
#[test]
fn a_zone_left_wakes_its_bodies_over_a_level_edited_since() {
    let files = Files::new().with_a_rack_in(level_of(3));
    for path in [level_of(3), RACK, SHELF] {
        let mut game = Game::start(&files);
        game.files = files.renaming(path, 1);

        game.open(3);

        assert!(!game.is_asleep(3), "asleep, {path} edited");
        assert_eq!(game.asleep(), ALL_ASLEEP, "{path} edited");
    }
}

/// **A save copies what a zone left was written over, not what stands as it is saved**: saved
/// again over a level edited since, the zone still wakes the day it opens.
#[test]
fn a_zone_left_wakes_however_often_the_game_is_saved_first() {
    let files = Files::new();
    let first = Game::start(&files).save();
    let edited = files.renaming(level_of(3), 1);
    let second = Game::load(&first, &edited, &[]).save();
    let third = Game::load(&second, &edited, &[]).save();

    let mut over_the_edited = Game::load(&third, &edited, &[]);
    let mut over_the_first = Game::load(&third, &files, &[]);

    over_the_first.open(3);
    assert!(over_the_first.is_asleep(3), "over the level it was left on");
    over_the_edited.open(3);
    assert!(
        !over_the_edited.is_asleep(3),
        "asleep over the edited level"
    );
}

/// **A zone opened over a new level and left again is asleep over that one.**
#[test]
fn a_zone_settled_over_a_new_level_stays_asleep_over_it() {
    let files = Files::new();
    let mut game = Game::start(&files);
    game.files = files.renaming(level_of(3), 1);
    game.open(3);
    assert!(!game.is_asleep(3), "asleep over the new level");
    game.settle();
    game.leave(3);

    game.open(3);

    assert!(game.is_asleep(3));
}
