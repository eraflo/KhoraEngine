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

//! Bodies saved asleep where a directive changed something: awake, as over a level that changed.

use super::*;

/// Returns the save of a game whose every body is asleep, the player having named the crates of
/// zones 1 and 3.
fn settled(files: &Files) -> SceneFile {
    let mut game = Game::start(files);
    game.open(3);
    for n in [1, 3] {
        let one = the(&game, within(n, id(CRATE)));
        assert!(game.world.set_component(one, Name::new("Mine")));
    }
    game.settle();
    game.leave(3);
    game.save()
}

/// Returns the directive by which the crate of zone `n` takes its name back.
fn renamed(n: u64) -> String {
    forget("renamed", level_of(n), id(CRATE), "Name", None)
}

/// **The bodies load awake where a directive changed a place**: all of those open when one of
/// their places changed, those of a zone left when it is that zone.
#[test]
fn a_directive_that_changes_a_place_wakes_its_bodies() {
    let files = Files::new();
    let save = settled(&files);
    for (n, open, is_left_asleep) in [(1, ALL_AWAKE, true), (3, ALL_ASLEEP, false)] {
        let mut game = Game::load(&save, &saying(&files, &[renamed(n)]), &[]);

        assert_eq!(directed(&game, "renamed").len(), 1, "of zone {n}");
        assert_eq!(game.asleep(), open, "of zone {n}");
        game.open(3);
        assert_eq!(game.is_asleep(3), is_left_asleep, "zone 3, of zone {n}");
    }
}

/// **A directive with nothing to do, or not met, wakes no one.**
#[test]
fn a_directive_that_changes_nothing_wakes_no_one() {
    let files = Files::new();
    let save = settled(&files);
    let nowhere = moved("lost", id(CRATE), level_of(1), "levels/moon.kscene");

    let mut game = Game::load(&save, &saying(&files, &[renamed(2), nowhere]), &[]);

    let told: Vec<&str> = unmet(&game).iter().map(|told| told.0).collect();
    assert_eq!(told, ["lost"]);
    assert_eq!(game.asleep(), ALL_ASLEEP);
    game.open(3);
    assert!(game.is_asleep(3));
}
