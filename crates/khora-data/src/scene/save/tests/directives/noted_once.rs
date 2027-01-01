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

//! A directive applied to a save is not applied again: what the player does since is his.

use super::*;

/// Returns the directive `name`, by which the crate of zone 1 takes its mass back.
pub(super) fn lighter(name: &str) -> String {
    forget(name, level_of(1), id(CRATE), "RigidBody", MASS)
}

/// Returns the directive `name`, by which the crate of zone 1 takes its place back.
pub(super) fn put_back(name: &str) -> String {
    let path = Some("translation");
    forget(name, level_of(1), id(CRATE), "Transform", path)
}

/// Returns the crate of zone 1 of `game`: its mass, its place and its name.
#[track_caller]
pub(super) fn crate_of(game: &Game) -> (f32, f32, &str) {
    state(game, the(game, within(1, id(CRATE))))
}

/// **A directive is applied once**: what the player makes of the value after stays through the
/// next save and load.
#[test]
fn a_directive_is_applied_once() {
    let files = Files::new();
    let save = played_in(&files, &[1]).save();
    let today = saying(&heavier(&files, level_of(1)), &[lighter("once")]);
    let mut game = Game::load(&save, &today, &[]);
    assert_eq!(crate_of(&game).0, PATCHED);
    let known = Some(BTreeSet::from(["once".to_owned()]));
    assert_eq!(game.zones.directives, known);
    play(&mut game, within(1, id(CRATE)));

    let again = game.save();

    assert_eq!(noted(&again), ["once"]);
    let game = Game::load(&again, &today, &[]);
    assert_eq!(crate_of(&game), PLAYED);
    assert_eq!(directed(&game, "once"), []);
    let mut forgetful = SaveFile::read(&again).expect("it reads");
    forgetful.directives.clear();
    let game = Game::load(&forgetful.to_file(), &today, &[]);
    assert_eq!(crate_of(&game).0, PATCHED, "a save that notes nothing");
}

/// **A directive the studio adds later is applied alone**: those the save notes are not.
#[test]
fn a_directive_added_since_is_applied_alone() {
    let files = Files::new();
    let save = played_in(&files, &[1]).save();
    let mut game = Game::load(&save, &saying(&files, &[lighter("first")]), &[]);
    play(&mut game, within(1, id(CRATE)));
    let again = game.save();
    // Written before the one applied already: its place in the file is not what tells it.
    let both = [put_back("second"), lighter("first")];

    let mut game = Game::load(&again, &saying(&files, &both), &[]);

    let (mass, _, name) = PLAYED;
    assert_eq!(crate_of(&game), (mass, 1.0, name));
    assert_eq!(noted(&game.save()), ["first", "second"]);
}

/// **A directive that finds nothing to do is noted all the same**: the player's first change of
/// the value, made after, is his.
#[test]
fn a_directive_with_nothing_to_do_is_noted() {
    let files = Files::new();
    let today = saying(&files, &[lighter("idle")]);
    let mut game = Game::load(&Game::start(&files).save(), &today, &[]);
    assert_eq!(directed(&game, "idle"), []);
    assert_eq!(unmet(&game), []);
    play(&mut game, within(1, id(CRATE)));

    let again = game.save();

    assert_eq!(noted(&again), ["idle"]);
    assert_eq!(crate_of(&Game::load(&again, &today, &[])), PLAYED);
}

/// **A game started since the directives needs none of them**: its first save notes them all, and
/// one the studio adds after is applied to it.
#[test]
fn a_new_game_notes_every_directive_there_is() {
    let files = Files::new();
    let said = [lighter("one"), put_back("two")];
    let save = played_in(&saying(&files, &said), &[1]).save();
    assert_eq!(noted(&save), ["one", "two"]);

    let game = Game::load(&save, &saying(&files, &said), &[]);

    assert_eq!(crate_of(&game), PLAYED);
    let [one, two] = said;
    let game = Game::load(&save, &saying(&files, &[one, two, lighter("three")]), &[]);
    let (_, x, name) = PLAYED;
    assert_eq!(crate_of(&game), (body().mass, x, name));
}

/// **A game goes on knowing the directives it needs no more**, those the studio took out of its
/// file too: put back, they are not applied again.
#[test]
fn a_directive_taken_out_of_the_file_stays_noted() {
    let files = Files::new();
    let said = saying(&files, &[lighter("once")]);
    let save = played_in(&said, &[1]).save();

    let again = Game::load(&save, &files, &[]).save();

    assert_eq!(noted(&again), ["once"]);
    assert_eq!(crate_of(&Game::load(&again, &said, &[])), PLAYED);
}
