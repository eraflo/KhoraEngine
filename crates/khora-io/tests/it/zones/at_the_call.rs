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

//! What a host does at the call beside the loads it files: another level put in the world, a
//! load done and told by its ticket.

use khora_data::scene::record::LoadReport;

use super::rig::{put, zone_of_level, Journey};

const WOOD: &str = "levels/wood.kscene";

/// **A world made another level by hand forgets its zones**, and a level opens in it afresh,
/// its travellers met again. An opening filed is still to land.
#[test]
fn a_world_made_another_level_forgets_its_zones() {
    for sheets_wait in [false, true] {
        let mut journey = Journey::with_woods(&[WOOD]);
        journey.sheets_wait = sheets_wait;
        journey.levels.edit(WOOD, |world| {
            let player = put(world, 9, "Player", 5.0);
            super::rig::make_traveller(world, player, "player");
        });
        journey.arrive(WOOD);
        let tree = journey.the("Tree 1");
        journey.walk(tree, 10.0);
        journey.leave(WOOD);
        let ticket = journey.open(WOOD);

        let zones = journey.engine.hub().zones().clone();
        let entities: Vec<_> = journey.world().iter_entities().collect();
        for entity in entities {
            journey.world().despawn(entity);
        }
        zones.forget_all(journey.world());
        journey.settle();

        journey.engine.assert_landed(ticket);
        assert_eq!(journey.x(journey.the("Tree 1")), 1.0);
        journey.the("Player");
        let active = journey.engine.world.active_zone();
        assert_eq!(active, Some(zone_of_level(WOOD)));
    }
}

/// **A load done at the call is told by its ticket**, once, like one that landed.
#[test]
fn a_load_done_at_the_call_is_told_by_its_ticket() {
    let mut journey = Journey::with_woods(&[WOOD]);
    let hub = journey.engine.hub();

    let done = hub.file_done(Ok(LoadReport::default()));
    let filed = journey.open(WOOD);

    assert_ne!(done, filed);
    assert!(!hub.is_pending(done));
    assert!(hub
        .take_outcome(done)
        .is_some_and(|outcome| outcome.is_ok()));
    assert!(hub.take_outcome(done).is_none());
}
