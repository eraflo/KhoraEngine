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
//! Several saved games filed before the first lands, some withdrawn.

use super::references::aim_at;
use super::rig::{stand, zone_of_level};
use super::saved::{another, assert_same_game, file_load, in_the_house, loaded, save, HOUSE};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// **Of two games filed, the last one not withdrawn is the one that runs**, its zones and its
/// sleepers alone, whenever the other was withdrawn.
#[test]
fn the_last_game_filed_is_the_one_that_runs() {
    let mut first = in_the_house(&[WOOD, TOWN]);
    let key = stand(first.world(), "Key", 0.0);
    for path in [WOOD, TOWN] {
        first.arrive(path);
    }
    let door = first.the_one_of(zone_of_level(TOWN), "Tree 1");
    aim_at(first.world(), key, door);
    first.leave(TOWN);
    let one = save(&mut first, Some(HOUSE));
    let mut second = loaded(&first, &one, Some(HOUSE));
    second.arrive(TOWN);
    second.leave(WOOD);
    let other = save(&mut second, Some(HOUSE));

    for withdrawn in [None, Some(0), Some(1)] {
        for frames in 0..3 {
            let context = format!("{withdrawn:?} withdrawn after {frames} frames");
            let mut there = another(&first);
            let filed = [&one, &other].map(|file| file_load(&mut there, file, Some(HOUSE)));
            for _ in 0..frames {
                there.frame();
            }
            let hub = there.engine.hub();
            // One that landed already is not withdrawn.
            let withdrawn = withdrawn.filter(|n: &usize| hub.is_pending(filed[*n]));
            if let Some(n) = withdrawn {
                hub.cancel(filed[n]);
            }
            there.settle();

            let (game, asleep) = match withdrawn {
                Some(1) => (&mut first, 1),
                _ => (&mut second, 0),
            };
            assert_same_game(&mut there, game, &context);
            assert_eq!(there.world().asleep_count(), asleep, "{context}");
        }
    }
}
