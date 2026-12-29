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

//! Going back to a checkpoint puts back the zones: open or left, the active one, what each
//! kept, and the travellers met.

use khora_io::zones::ZoneStage;

use super::rig::{make_traveller, put, stand, zone_of_level, Journey};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";
const CAVE: &str = "levels/cave.kscene";

impl Journey {
    fn lay_a_checkpoint(&mut self) {
        let checkpoints = self.engine.checkpoints();
        let laid = checkpoints.lay(&mut self.engine.world);
        laid.expect("few are laid");
    }

    /// Goes back to the checkpoint laid last, and waits for it.
    #[track_caller]
    fn go_back(&mut self) {
        let checkpoints = self.engine.checkpoints();
        assert!(checkpoints.go_back(&mut self.engine.world));
        self.settle();
        assert!(!checkpoints.is_returning());
    }
}

/// Three levels of trees, each with a player of its own, and a horse in the town.
fn with_players() -> Journey {
    let journey = Journey::with_woods(&[WOOD, TOWN, CAVE]);
    for path in [WOOD, TOWN, CAVE] {
        journey.levels.edit(path, |world| {
            let player = put(world, 9, "Player", 5.0);
            make_traveller(world, player, "player");
            if path == TOWN {
                let horse = put(world, 8, "Horse", 6.0);
                make_traveller(world, horse, "horse");
            }
        });
    }
    journey
}

/// **Going back to when a zone was open opens it again**, as it was then: the same
/// entities, the active one, and the levels entered since never were.
#[test]
fn going_back_reopens_the_zone() {
    for sheets_wait in [false, true] {
        let mut journey = with_players();
        journey.sheets_wait = sheets_wait;
        journey.arrive(WOOD);
        let [tree, player] = ["Tree 1", "Player"].map(|name| journey.the(name));
        journey.walk(tree, 10.0);
        let before = journey.states();
        journey.lay_a_checkpoint();
        journey.walk(tree, 99.0);
        journey.leave(WOOD);
        journey.arrive(TOWN);
        journey.the("Horse");
        assert!(journey.world().despawn(player));

        journey.go_back();

        assert_eq!(journey.states(), before);
        let world = &journey.engine.world;
        assert_eq!(world.active_zone(), Some(zone_of_level(WOOD)));
        assert_eq!(world.zone_of(tree), Some(zone_of_level(WOOD)));
        assert_eq!((journey.the("Tree 1"), journey.x(tree)), (tree, 10.0));
        assert_eq!(journey.the("Player"), player);
        assert!(journey.called("Horse").is_empty());
        // What it kept as it was left since is no more: it is left from here.
        journey.walk(tree, 20.0);
        journey.leave(WOOD);
        journey.arrive(WOOD);
        assert_eq!(journey.x(journey.the("Tree 1")), 20.0);
        assert_eq!(journey.the("Player"), player);
        journey.arrive(TOWN);
        journey.the("Horse");
    }
}

/// **Going back to before a zone was opened closes it**, as if nobody ever went there: its
/// travellers are met again.
#[test]
fn going_back_to_before_an_opening_closes_it() {
    let mut journey = with_players();
    stand(journey.world(), "Mine", 0.0);
    journey.lay_a_checkpoint();
    journey.arrive(WOOD);
    let tree = journey.the("Tree 1");
    journey.walk(tree, 10.0);

    journey.go_back();

    assert_eq!(journey.states(), []);
    assert_eq!(journey.engine.world.active_zone(), None);
    journey.the("Mine");
    assert_eq!(journey.engine.world.entity_count(), 1);
    journey.arrive(WOOD);
    assert_eq!(journey.x(journey.the("Tree 1")), 1.0, "as the level says");
    journey.the("Player");
}

/// **Going back to when a zone was being opened opens it**, once.
#[test]
fn going_back_while_a_zone_loads() {
    let mut journey = with_players();
    journey.open(WOOD);
    journey.lay_a_checkpoint();
    journey.settle();
    let tree = journey.the("Tree 1");
    journey.walk(tree, 10.0);
    journey.leave(WOOD);

    journey.go_back();

    assert_eq!(journey.stage(zone_of_level(WOOD)), Some(ZoneStage::Open));
    let active = journey.engine.world.active_zone();
    assert_eq!(active, Some(zone_of_level(WOOD)));
    assert_eq!(journey.engine.world.entity_count(), 4);
    assert_eq!(journey.x(journey.the("Tree 1")), 1.0, "as it was opened");
    journey.the("Player");
}

/// **An opening asked for since the checkpoint goes with the return**, landed or not.
#[test]
fn an_opening_asked_for_since_is_undone() {
    let mut journey = with_players();
    journey.lay_a_checkpoint();
    journey.open(WOOD);

    journey.go_back();

    assert_eq!(journey.states(), []);
    assert_eq!(journey.engine.world.entity_count(), 0);
    journey.arrive(WOOD);
    journey.the("Player");
}

/// **A zone left before the checkpoint is found as it was left then**, whatever was done in
/// it since.
#[test]
fn going_back_finds_a_zone_left_as_it_was_left() {
    for sheets_wait in [false, true] {
        let mut journey = with_players();
        journey.sheets_wait = sheets_wait;
        journey.arrive(WOOD);
        let tree = journey.the("Tree 1");
        journey.walk(tree, 10.0);
        journey.leave(WOOD);
        journey.lay_a_checkpoint();
        journey.arrive(WOOD);
        let tree = journey.the("Tree 1");
        journey.walk(tree, 30.0);
        journey.leave(WOOD);

        journey.go_back();

        let left = Some(ZoneStage::Closed { problem: None });
        assert_eq!(journey.stage(zone_of_level(WOOD)), left);
        assert_eq!(journey.engine.world.active_zone(), None);
        journey.arrive(WOOD);
        assert_eq!(journey.x(journey.the("Tree 1")), 10.0, "{sheets_wait}");
    }
}

/// **A checkpoint kept keeps the zones as they are now.**
#[test]
fn a_checkpoint_kept_leaves_the_zones_as_they_are() {
    let mut journey = with_players();
    journey.arrive(WOOD);
    journey.lay_a_checkpoint();
    journey.leave(WOOD);
    journey.arrive(TOWN);
    let states = journey.states();

    let checkpoints = journey.engine.checkpoints();
    assert!(checkpoints.keep(&mut journey.engine.world));
    journey.settle();

    assert_eq!(journey.states(), states);
    let active = journey.engine.world.active_zone();
    assert_eq!(active, Some(zone_of_level(TOWN)));
}
