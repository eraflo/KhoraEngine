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

//! Bodies asleep elsewhere than where their level brought them, that level changed since.

use super::*;

/// Returns a game whose zone `from` was left for good by its crate, now in the zone of number
/// `to`, in none for 0; zone 3 is left, every body asleep.
#[track_caller]
fn with_a_guest(files: &Files, from: u64, to: u64) -> Game {
    let mut game = Game::start(files);
    game.open(3);
    let [one] = game.bodies(from)[..] else {
        panic!("one crate in zone {from}");
    };
    let to = (to > 0).then(|| zone(to));
    assert!(game.world.move_to_zone(one, to));
    game.settle();
    game.leave(3);
    game
}

/// **One caught up with the level it left wakes every body that loads**: it may not be what they
/// rest on any more. That level changed elsewhere wakes no one.
#[test]
fn a_guest_caught_up_with_its_level_wakes_the_bodies() {
    let files = Files::new();
    let save = with_a_guest(&files, 3, 0).save();
    let same = Game::load(&save, &files, &[]);
    assert_eq!(same.bodies(0).len(), 2, "the house's crate and the guest");
    assert_eq!(same.asleep(), ALL_ASLEEP, "over the same levels");
    let beside = Game::load(&save, &files.renaming(level_of(3), 1), &[]);
    assert_eq!(beside.asleep(), ALL_ASLEEP, "the floor it left changed");
    let caught_up = files.renaming(level_of(3), 2);

    let mut game = Game::load(&save, &caught_up, &[]);

    assert_eq!(game.asleep(), ALL_AWAKE, "the guest itself changed");
    game.settle();
    let since = Game::load(&game.save(), &caught_up, &[]);
    assert_eq!(since.asleep(), ALL_ASLEEP, "caught up already");
}

/// **A guest of a zone left wakes the bodies of that zone as it opens**, caught up with the
/// level it left.
#[test]
fn a_guest_of_a_zone_left_wakes_its_bodies_as_it_opens() {
    let files = Files::new();
    let save = with_a_guest(&files, 1, 3).save();
    // Zone 1 has no body left: only zone 3 is looked at.
    let mut same = Game::load(&save, &files, &[]);
    same.open(3);
    assert_eq!(same.bodies(3).len(), 2, "the barn's crate and the guest");
    assert!(same.is_asleep(3), "over the same levels");

    let mut game = Game::load(&save, &files.renaming(level_of(1), 2), &[]);
    game.open(3);

    assert!(!game.is_asleep(3), "asleep, the guest changed");
}
