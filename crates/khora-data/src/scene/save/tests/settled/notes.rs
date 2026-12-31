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

//! What a sheet says it was written over.

use super::*;
use crate::scene::{capture_save, write_save_file, Digest, NoStamps};

/// Returns what the sheet of `save` that `key` names says it was written over.
#[track_caller]
fn over(save: &SaveFile, key: SheetKey) -> Option<Digest> {
    sheet(save, key).over
}

/// Every sheet of a game with three zones.
fn every_key() -> [SheetKey; 4] {
    let [one, two, three] = [1, 2, 3].map(|n| SheetKey::Zone(zone(n)));
    [SheetKey::Game, one, two, three]
}

/// **Every sheet of a game says what it was written over**, the game's own and each zone's,
/// open or left, and says the same as long as nothing under it changed.
#[test]
fn every_sheet_says_what_it_was_written_over() {
    let files = Files::new().with_a_rack_in(level_of(1));
    let mut game = Game::start(&files);
    let save = SaveFile::read(&game.save()).expect("it reads");
    let notes = every_key().map(|key| over(&save, key));
    assert!(notes.iter().all(Option::is_some), "{notes:?}");
    assert_ne!(notes[1], notes[2], "a rack stands in one of them");

    game.settle();
    let again = SaveFile::read(&game.save()).expect("it reads");

    assert_eq!(every_key().map(|key| over(&again, key)), notes);
}

/// **A zone left says in memory what its sheet says in a save.**
#[test]
fn a_zone_left_says_the_same_in_memory_and_in_a_save() {
    let mut game = Game::start(&Files::new());
    let left = Arc::clone(&game.zones.closed[&zone(3)]);
    let written = left.written().expect("it is written");
    let in_memory = read_save_file(&written.file).expect("it reads").over;
    assert!(in_memory.is_some(), "it says nothing");

    let save = SaveFile::read(&game.save()).expect("it reads");

    assert_eq!(over(&save, SheetKey::Zone(zone(3))), in_memory);
}

/// **A game without a level of its own says so**: that nothing is under it is something said.
#[test]
fn a_game_without_a_level_says_it_was_written_over_nothing() {
    let mut files = Files::new();
    files.levels.remove(&asset(HOUSE));
    let mut game = Game::start(&files);

    let save = SaveFile::read(&game.save()).expect("it reads");

    assert!(over(&save, SheetKey::Game).is_some(), "it says nothing");
}

/// **A sheet captured apart from a file does not say what it is over.**
#[test]
fn a_sheet_captured_apart_from_a_file_says_nothing_of_what_it_is_over() {
    let level = yard();
    let save = capture_save(&opened(&level), asset(HOUSE), &level, &NoStamps);

    assert_eq!(save.expect("it is captured").over, None);
}

/// **One sheet that does not say what it was written over wakes the bodies**: all that load for
/// a place that is open, its own alone for a zone left.
#[test]
fn a_sheet_that_does_not_say_what_it_is_over_wakes_the_bodies() {
    let files = Files::new();
    let save = Game::start(&files).save();
    for key in every_key() {
        let mut forgetful = SaveFile::read(&save).expect("it reads");
        let silent = SaveRecord {
            over: None,
            ..sheet(&forgetful, key)
        };
        let silent = write_save_file(&silent, &CompactEncoding).expect("it is written");
        forgetful.set_sheet(key, silent);

        let mut game = Game::load(&forgetful.to_file(), &files, &[]);

        let is_left = key == SheetKey::Zone(zone(3));
        assert_eq!(game.asleep(), [is_left; 3], "{key} says nothing");
        game.open(3);
        assert_eq!(game.is_asleep(3), !is_left, "zone 3, {key} says nothing");
    }
}
