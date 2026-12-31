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

//! Bodies saved asleep in a game whose open zone lost its level: the zone is left, and those that
//! travel are let off into the game.

use super::*;
use crate::ecs::Traveller;

/// Returns `files` without the level of the zone of number `n`.
fn without_level(files: &Files, n: u64) -> Files {
    let mut files = files.clone();
    assert!(files.levels.remove(&asset(level_of(n))).is_some());
    files
}

/// Has `one` travel, and puts it in zone 1 of `game`.
#[track_caller]
fn board(game: &mut Game, one: EntityId) {
    let traveller = game.world.add_component(one, Traveller::default());
    traveller.expect("it did not travel");
    assert!(game.world.move_to_zone(one, Some(zone(1))));
}

/// Makes a crate that travels in zone 1 of `game`, asleep.
#[track_caller]
fn board_a_crate(game: &mut Game) {
    let made = put(&mut game.world, 100, "Made", 5.0);
    game.world.add_component(made, body()).expect("it had none");
    board(game, made);
    game.settle();
}

/// Lays a shelf that travels in zone 1 of `game`.
#[track_caller]
fn board_a_shelf(game: &mut Game) {
    let shelf = lay_stamp(&mut game.world, asset(SHELF), &game.files).expect("it is laid");
    board(game, shelf);
}

/// How someone boards zone 1 of a game.
type Boarding = fn(&mut Game);

/// **Every body that loads is awake once an open zone lost its level**, those let off into the
/// game among them: what held them is gone. Saved again so, they load asleep.
#[test]
fn an_open_zone_without_its_level_wakes_every_body() {
    let files = Files::new();
    let lacking = without_level(&files, 1);
    for (aboard, own) in [(None, 1), (Some(board_a_crate as Boarding), 2)] {
        let mut game = Game::start(&files);
        aboard.iter().for_each(|board| board(&mut game));
        let save = game.save();
        assert_eq!(Game::load(&save, &files, &[]).asleep(), ALL_ASLEEP);

        let mut game = Game::load(&save, &lacking, &[level_of(1)]);

        assert_eq!(game.bodies(0).len(), own, "the house's, and one let off");
        assert!(!game.is_asleep(0), "{own} bodies in the game");
        assert!(!game.is_asleep(2), "zone 2, {own} bodies in the game");
        game.settle();
        let again = Game::load(&game.save(), &lacking, &[level_of(1)]);
        assert!(again.is_asleep(0) && again.is_asleep(2), "as it was saved");
    }
}

/// Loads, without the level of zone 1, a save of a game over `files` that `board` had someone
/// board, then opens zone 1 once that level is back as it was; returns the game.
#[track_caller]
fn opened_once_its_level_is_back(files: &Files, board: Boarding) -> Game {
    let mut game = Game::start(files);
    board(&mut game);
    let save = game.save();
    assert_eq!(Game::load(&save, files, &[]).asleep(), ALL_ASLEEP);
    let mut game = Game::load(&save, &without_level(files, 1), &[level_of(1)]);
    game.files = files.clone();
    game.open(1);
    game
}

/// **A zone left for lack of its level finds its bodies asleep once that level is back as it
/// was**, when it let no one off.
#[test]
fn a_zone_whose_level_is_back_as_it_was_finds_its_bodies_asleep() {
    let game = opened_once_its_level_is_back(&Files::new(), |_| ());

    assert!(game.is_asleep(1));
}

/// **A zone that let someone off for lack of its level wakes its bodies as it opens again**: one
/// may lie on who left. Left once more, it finds them asleep.
#[test]
fn a_zone_that_let_someone_off_wakes_its_bodies_once_its_level_is_back() {
    let files = Files::new();
    let cases: [(&str, Boarding); 2] = [("a crate", board_a_crate), ("an imprint", board_a_shelf)];
    for (what, board) in cases {
        let mut game = opened_once_its_level_is_back(&files, board);

        assert!(!game.is_asleep(1), "asleep, {what} let off");
        game.settle();
        game.leave(1);
        game.open(1);
        assert!(game.is_asleep(1), "awake, {what} let off long ago");
    }
}
