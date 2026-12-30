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
//! What went from one place of a game to another, saved with it: from its house to a zone, out of
//! one, and between two.

use super::references::aim_at;
use super::rig::zone_of_level;
use super::saved::{assert_same_game, in_the_house, loaded, one_of, save, HOUSE};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// **What was moved to another place is found there after a load**, once, with what hangs from it
/// and those of its former place that name it, the place it went to or came from left or not.
#[test]
fn what_moved_to_another_place_is_found_there() {
    let places = [None, Some(WOOD), Some(TOWN)];
    for (from, to) in places.iter().flat_map(|from| places.map(|to| (*from, to))) {
        if from == to {
            continue;
        }
        for left in places {
            let context = format!("{from:?} to {to:?}, {left:?} left");
            let mut journey = in_the_house(&[WOOD, TOWN]);
            for path in [WOOD, TOWN] {
                journey.arrive(path);
            }
            let [from, to] = [from, to].map(|path| path.map(zone_of_level));
            let [moved, stays, hung] =
                ["Tree 1", "Tree 2", "Tree 3"].map(|name| one_of(&journey, from, name));
            let world = journey.world();
            assert!(world.set_parent(hung, Some(moved)));
            for (one, whom) in [(stays, moved), (moved, stays), (hung, stays)] {
                aim_at(world, one, whom);
            }
            assert!(world.move_to_zone(moved, to));
            if let Some(path) = left {
                journey.leave(path);
            }
            let file = save(&mut journey, Some(HOUSE));

            let mut again = loaded(&journey, &file, Some(HOUSE));

            assert_same_game(&mut again, &mut journey, &context);
            if let Some(path) = left {
                for game in [&mut journey, &mut again] {
                    game.arrive(path);
                }
                assert_same_game(&mut again, &mut journey, &context);
            }
        }
    }
}
