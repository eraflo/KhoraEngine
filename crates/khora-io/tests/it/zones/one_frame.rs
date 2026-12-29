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

//! Zones opened on the frame a return to a checkpoint, or another scene, is asked for: each
//! lands on what came before it.

use khora_core::ecs::ZoneId;
use khora_data::scene::loading::LoadKind;
use khora_io::zones::ZoneStage;

use super::rig::{zone_of_level, Journey};
use crate::checkpoints_over_scene_loads::scene_of;

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

fn lay_a_checkpoint(journey: &mut Journey) {
    let checkpoints = journey.engine.checkpoints();
    let laid = checkpoints.lay(&mut journey.engine.world);
    laid.expect("few are laid");
}

/// Asks to go back to the checkpoint laid last: done at the next boundary.
#[track_caller]
fn ask_to_go_back(journey: &mut Journey) {
    let checkpoints = journey.engine.checkpoints();
    assert!(checkpoints.go_back(&mut journey.engine.world));
}

/// Opens the wood, moves its first tree to `x`, and leaves.
#[track_caller]
fn walk_the_wood(journey: &mut Journey, x: f32) {
    journey.arrive(WOOD);
    let tree = journey.the("Tree 1");
    journey.walk(tree, x);
    journey.leave(WOOD);
}

/// **A level opened behind another scene opens afresh**: what was done there belonged to the
/// game the scene took the place of.
#[test]
fn a_zone_left_then_opened_behind_a_new_scene_is_as_its_level_says() {
    let mut journey = Journey::with_woods(&[WOOD]);
    walk_the_wood(&mut journey, 10.0);

    let scene = journey.engine.file(LoadKind::Replace(scene_of("New")));
    let wood = journey.open(WOOD);
    journey.settle();

    for ticket in [scene, wood] {
        journey.engine.assert_landed(ticket);
    }
    assert_eq!(journey.x(journey.the("Tree 1")), 1.0);
}

/// **A zone opened behind a return is found as it was left then**, not as it was left since.
#[test]
fn a_zone_opened_behind_a_return_is_as_it_was_left_then() {
    let mut journey = Journey::with_woods(&[WOOD]);
    walk_the_wood(&mut journey, 10.0);
    lay_a_checkpoint(&mut journey);
    walk_the_wood(&mut journey, 30.0);

    ask_to_go_back(&mut journey);
    journey.open(WOOD);
    journey.settle();

    assert_eq!(journey.stage(zone_of_level(WOOD)), Some(ZoneStage::Open));
    assert_eq!(journey.x(journey.the("Tree 1")), 10.0);
}

/// **A zone the return opens again is there once**, though its opening was asked behind it.
#[test]
fn a_zone_opened_behind_a_return_that_opens_it_is_there_once() {
    let mut journey = Journey::with_woods(&[WOOD]);
    journey.arrive(WOOD);
    lay_a_checkpoint(&mut journey);
    journey.leave(WOOD);

    ask_to_go_back(&mut journey);
    journey.open(WOOD);
    journey.settle();

    assert_eq!(journey.called("Tree 1").len(), 1);
    assert_eq!(journey.stage(zone_of_level(WOOD)), Some(ZoneStage::Open));
    journey.leave(WOOD);
    assert_eq!(journey.engine.world.entity_count(), 0);
}

/// **A checkpoint gone back to twice is the same each time**, a zone it holds as left found
/// as it was.
#[test]
fn a_checkpoint_gone_back_to_twice_finds_the_zone_each_time() {
    for sheets_wait in [false, true] {
        let mut journey = Journey::with_woods(&[WOOD]);
        journey.sheets_wait = sheets_wait;
        journey.arrive(WOOD);
        let tree = journey.the("Tree 1");
        journey.walk(tree, 10.0);
        assert!(journey.close(zone_of_level(WOOD)));
        lay_a_checkpoint(&mut journey);
        for _ in 0..3 {
            journey.arrive(WOOD);
            assert_eq!(journey.x(journey.the("Tree 1")), 10.0, "{sheets_wait}");
            assert_eq!(journey.engine.world.entity_count(), 3);
            let tree = journey.the("Tree 1");
            journey.walk(tree, 30.0);
            ask_to_go_back(&mut journey);
            journey.settle();
        }
    }
}

/// **A name a return gives back to its level opens no other**: the opening asked behind the
/// return says so, and the level is found as it was left then.
#[test]
fn a_name_given_back_by_a_return_opens_no_other_level() {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    let zone = ZoneId::named("place");
    journey.arrive_as(zone, WOOD);
    let tree = journey.the("Tree 1");
    journey.walk(tree, 10.0);
    journey.leave_zone(zone);
    lay_a_checkpoint(&mut journey);
    journey.engine.file(LoadKind::Replace(scene_of("New")));
    journey.settle();
    assert_eq!(journey.stage(zone), None, "premise: the scene forgot it");

    ask_to_go_back(&mut journey);
    let town = journey.try_open(zone, TOWN).expect("no level has the name");
    journey.settle();

    let outcome = journey.engine.hub().take_outcome(town);
    assert!(outcome.expect("it ended").is_err());
    let left = ZoneStage::Closed { problem: None };
    assert_eq!(journey.stage(zone), Some(left));
    journey.arrive_as(zone, WOOD);
    assert_eq!(journey.x(journey.the("Tree 1")), 10.0);
}
