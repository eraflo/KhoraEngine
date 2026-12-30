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

//! Two places opened at once, one of which brings what the other has waiting.

use super::authors::{above, authored, carry};
use super::references::{aim_at, aimed_at};
use super::rig::{put, stand, zone_of_level, Journey};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// The numbers of the crate and of its lid in the wood.
const CRATE: u64 = 20;
const LID: u64 = 30;

/// **The lid is the one it was, whichever of the two places lands first**: the wood, whose
/// author hung it from the crate since, or the town where the crate went.
#[test]
fn what_one_brings_as_the_other_has_it_wait_is_one_and_the_same() {
    for order in [[WOOD, TOWN], [TOWN, WOOD]] {
        for is_named in [false, true] {
            let mut journey = Journey::with_woods(&[WOOD, TOWN]);
            journey.levels.edit(WOOD, |world| {
                put(world, CRATE, "Crate", 20.0);
                put(world, LID, "Lid", 30.0);
            });
            order.iter().for_each(|path| journey.arrive(path));
            let [crate_, lid] = ["Crate", "Lid"].map(|name| journey.the(name));
            let known = journey.world().persistent_id(lid);
            carry(&mut journey, crate_, Some(zone_of_level(TOWN)));
            if is_named {
                let guard = stand(journey.world(), "Guard", 0.0);
                assert!(journey.world().move_to_zone(guard, None));
                aim_at(journey.world(), guard, lid);
            }
            order.iter().for_each(|path| journey.leave(path));
            journey.levels.edit(WOOD, |world| {
                let [lid, crate_] = [LID, CRATE].map(|number| authored(world, number));
                assert!(world.set_parent(lid, Some(crate_)));
            });

            let tickets = order.map(|path| journey.open(path));
            journey.settle();

            let context = format!("{order:?}, named: {is_named}");
            for ticket in tickets {
                journey.engine.assert_landed(ticket);
            }
            let lid = journey.the("Lid");
            let on = above(&journey, lid);
            assert_eq!(on, Some(journey.the("Crate")), "{context}");
            assert_eq!(journey.world().persistent_id(lid), known, "{context}");
            assert_eq!(journey.world().known_as(known.expect("alive")), Some(lid));
            if is_named {
                let aimed = aimed_at(&journey.engine.world, journey.the("Guard"));
                assert_eq!(aimed, lid, "{context}");
            }
        }
    }
}
