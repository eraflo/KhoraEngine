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

//! Where a value is forgotten: in each place opened from its level, the game's own or a zone, open
//! or left, and in no other.

use super::*;

/// Returns the mass of the crate of place `n`, as its zone knows it.
#[track_caller]
fn mass(game: &Game, n: u64) -> f32 {
    state(game, the(game, within(n, id(CRATE)))).0
}

/// **A value is forgotten in every zone opened from its level**, and in no zone of another.
#[test]
fn a_value_is_forgotten_in_each_zone_of_its_level() {
    let files = Files::new();
    let mut game = Game::start(&files);
    game.open_as(zone(4), level_of(1));
    for n in [0, 1, 2, 4] {
        play(&mut game, within(n, id(CRATE)));
    }
    let save = game.save();
    let lighter = forget("lighter", level_of(1), id(CRATE), "RigidBody", MASS);
    let today = heavier(&files, level_of(1));

    let game = Game::load(&save, &saying(&today, &[lighter]), &[]);

    let masses = [0, 1, 2, 4].map(|n| mass(&game, n));
    assert_eq!(masses, [PLAYED.0, PATCHED, PLAYED.0, PATCHED]);
    let whom: BTreeSet<_> = directed(&game, "lighter")
        .iter()
        .map(|told| told.0)
        .collect();
    assert_eq!(whom, [1, 4].map(|n| Some(within(n, id(CRATE)))).into());
}

/// **A value of the game's own level is forgotten**, those of its zones not.
#[test]
fn a_value_of_the_games_own_level_is_forgotten() {
    let files = Files::new();
    let save = played_in(&files, &[0, 1]).save();
    let lighter = forget("lighter", HOUSE, id(CRATE), "RigidBody", MASS);
    let today = heavier(&files, HOUSE);

    let game = Game::load(&save, &saying(&today, &[lighter]), &[]);

    let (_, x, name) = PLAYED;
    let own = the(&game, id(CRATE));
    assert_eq!(state(&game, own), (PATCHED, x, name));
    assert_eq!(mass(&game, 1), PLAYED.0);
    let expected = [(Some(id(CRATE)), "RigidBody", "mass")];
    assert_eq!(directed(&game, "lighter"), expected);
}

/// **A value of a zone left is forgotten as the save is read**, and told then: the zone opened
/// later has the level's.
#[test]
fn a_value_of_a_zone_left_is_forgotten_as_the_save_is_read() {
    let files = Files::new();
    let save = played_in(&files, &[1, 3]).save();
    let today = heavier(&files, level_of(3));
    let mut without = Game::load(&save, &today, &[]);
    without.open(3);
    assert_eq!(mass(&without, 3), PLAYED.0, "no directive");
    let lighter = forget("lighter", level_of(3), id(CRATE), "RigidBody", MASS);

    let mut game = Game::load(&save, &saying(&today, &[lighter]), &[]);

    let known = within(3, id(CRATE));
    let expected = [(Some(known), "RigidBody", "mass")];
    assert_eq!(directed(&game, "lighter"), expected);
    game.open(3);
    let (_, x, name) = PLAYED;
    assert_eq!(state(&game, the(&game, known)), (PATCHED, x, name));
    assert_eq!(mass(&game, 1), PLAYED.0, "of another level");
}

/// **What was forgotten of a zone left stays so in the next save**: the studio's file gone, the
/// zone still opens with the level's value.
#[test]
fn a_zone_left_stays_as_the_directive_made_it_in_the_next_save() {
    let files = Files::new();
    let save = played_in(&files, &[3]).save();
    let today = heavier(&files, level_of(3));
    let lighter = forget("lighter", level_of(3), id(CRATE), "RigidBody", MASS);
    let again = Game::load(&save, &saying(&today, &[lighter]), &[]).save();

    let mut game = Game::load(&again, &today, &[]);
    game.open(3);

    let (_, x, name) = PLAYED;
    let one = the(&game, within(3, id(CRATE)));
    assert_eq!(state(&game, one), (PATCHED, x, name));
}
