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

//! What a save notes of the studio's directives, the order they are applied in, and a file of them
//! that cannot be read.

use khora_core::scene::SAVE_MAGIC_BYTES;

use super::moved::{before_and_after, hurt, to_the_attic, ATTIC, BOSS};
use super::noted_once::{crate_of, lighter};
use super::*;
use crate::scene::file::file_with;
use crate::scene::SceneFileReadError;

/// **A save reads back the names it notes**, as many as there are.
#[test]
fn a_save_reads_back_the_names_it_notes() {
    let mut save = a_save();
    let names = ["armour starts at 50", "the boss goes to the tower", "é"];
    save.directives = names.map(str::to_owned).into();

    let read = SaveFile::read(&save.to_file()).expect("it reads");

    assert_eq!(read.directives, save.directives);
    assert_eq!(read, save);
}

/// **A save of the format that notes no directive is refused by the name of its format.**
#[test]
fn a_save_of_the_format_that_notes_nothing_is_refused() {
    let sound = a_save().to_file();
    let former = file_with(SAVE_MAGIC_BYTES, "KH_SAVE_V2", sound.payload.clone());
    assert!(SaveFile::read(&sound).is_ok());

    let read = SaveFile::read(&former.expect("it is wrapped"));

    let refused = SceneFileReadError::UnknownEncoding("KH_SAVE_V2".to_owned());
    assert_eq!(read, Err(refused));
}

/// **Directives are applied in the order of their file**: a value forgotten in the level an entity
/// goes to is the player's still when it is forgotten before it goes.
#[test]
fn directives_are_applied_in_the_order_of_their_file() {
    let [before, after] = before_and_after();
    let mut game = Game::start(&before);
    hurt(&mut game);
    let save = game.save();
    let healed = forget("healed", level_of(ATTIC), id(BOSS), "RigidBody", MASS);
    for (directives, mass) in [
        ([to_the_attic(), healed.clone()], 40.0),
        ([healed, to_the_attic()], PLAYED.0),
    ] {
        let game = Game::load(&save, &saying(&after, &directives), &[]);

        let boss = called(&game, "Attic boss");
        let expected = (mass, PLAYED.1, "Attic boss");
        assert_eq!(state(&game, boss), expected, "{directives:?}");
        assert_eq!(unmet(&game), []);
    }
}

/// Returns `files`, whose directives do not parse.
fn unreadable(files: &Files) -> Files {
    let mut files = files.clone();
    files.directives = Some("[Forget(".to_owned());
    files
}

/// **A file of directives that cannot be read never costs a player his save**: the game loads as
/// it was, one thing says why, and the directives are applied once the file reads.
#[test]
fn a_file_that_cannot_be_read_leaves_the_save_to_the_player() {
    let files = Files::new();
    let save = played_in(&files, &[1]).save();

    let mut game = Game::load(&save, &unreadable(&files), &[]);

    assert_eq!(crate_of(&game), PLAYED);
    let told = unmet(&game);
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(!told[0].1.is_empty(), "no reason");
    assert_eq!(game.said.len(), 1, "{:?}", game.said);
    assert_eq!(game.zones.directives, Some(BTreeSet::new()));
    let again = game.save();
    assert_eq!(noted(&again), [""; 0]);
    let mended = saying(&files, &[lighter("late")]);
    let game = Game::load(&again, &mended, &[]);
    assert_eq!(crate_of(&game).0, body().mass, "applied once it reads");
}

/// **A file that cannot be read makes no save forget what it noted.**
#[test]
fn a_file_that_cannot_be_read_takes_no_note_away() {
    let files = Files::new();
    let said = saying(&files, &[lighter("once")]);
    let save = played_in(&said, &[1]).save();

    let again = Game::load(&save, &unreadable(&files), &[]).save();

    assert_eq!(noted(&again), ["once"]);
    assert_eq!(crate_of(&Game::load(&again, &said, &[])), PLAYED);
}

/// **A game is saved though the file cannot be read**, and notes nothing it does not know.
#[test]
fn a_new_game_is_saved_though_the_file_cannot_be_read() {
    let files = Files::new();

    let save = played_in(&unreadable(&files), &[1]).save();

    assert_eq!(noted(&save), [""; 0]);
    let game = Game::load(&save, &saying(&files, &[lighter("late")]), &[]);
    assert_eq!(crate_of(&game).0, body().mass);
}
