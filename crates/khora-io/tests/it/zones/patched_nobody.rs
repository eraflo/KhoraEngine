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

//! Whom the player had one away from its level name no more, it names no more after a patch.

use khora_core::ecs::entity::EntityId;
use khora_data::ecs::Traveller;

use super::authors::{carry, known_in, live, put_player, reloaded, retitle};
use super::references::{aim_at, aimed_at};
use super::rig::{make_traveller, put, stand, zone_of_level, Journey};
use super::saved::save;

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// The numbers of the wood's guard and lid in its level.
const GUARD: u64 = 20;
const LID: u64 = 30;

/// A game in a wood and a town, the guard of the wood, now in the town, aiming at the lid or at
/// the player.
fn with_a_guard_in_town(aims_at_the_player: bool) -> (Journey, EntityId) {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    journey.levels.edit(WOOD, |world| {
        let player = put_player(world);
        let lid = put(world, LID, "Lid", 30.0);
        let guard = put(world, GUARD, "Guard", 20.0);
        aim_at(world, guard, if aims_at_the_player { player } else { lid });
    });
    for path in [WOOD, TOWN] {
        journey.arrive(path);
    }
    let guard = journey.the("Guard");
    carry(&mut journey, guard, Some(zone_of_level(TOWN)));
    (journey, guard)
}

/// Has `guard` aim at one that is destroyed then.
fn aim_at_no_one(journey: &mut Journey, guard: EntityId) {
    let world = journey.world();
    let ghost = stand(world, "Ghost", 0.0);
    let aim = world.components().key_named("Aim").expect("declared");
    assert!(world.remove_component_by_key(guard, aim));
    aim_at(world, guard, ghost);
    assert!(world.despawn(ghost));
}

/// Returns whether the guard aims at someone, the game loaded after its author renamed it.
fn aims_after_a_patch(journey: &mut Journey) -> bool {
    let file = save(journey, None);
    journey
        .levels
        .edit(WOOD, |world| retitle(world, GUARD, "Knight"));
    let (again, _) = reloaded(journey, &file, None);
    let world = &again.engine.world;
    world.contains(aimed_at(world, again.the("Knight")))
}

/// **A guard aims at no one still**, the one its level has it aim at alive, where it was or hung
/// from another by the player.
#[test]
fn a_guard_does_not_aim_again_at_one_hung_elsewhere() {
    for is_hung in [false, true] {
        let (mut journey, guard) = with_a_guard_in_town(false);
        if is_hung {
            let [lid, tree] = [LID, 2].map(|number| live(&journey, known_in(WOOD, number)));
            assert!(journey.world().set_parent(lid, Some(tree)));
        }

        aim_at_no_one(&mut journey, guard);

        assert!(!aims_after_a_patch(&mut journey), "hung: {is_hung}");
    }
}

/// **A guard aims at no one still**, the player its level has it aim at alive, under another
/// name since, and named by another in its place.
#[test]
fn a_guard_does_not_aim_again_at_a_player_renamed() {
    for is_renamed in [false, true] {
        let (mut journey, guard) = with_a_guard_in_town(true);
        let player = journey.the("Player");
        let other = stand(journey.world(), "Other", 0.0);
        carry(&mut journey, other, Some(zone_of_level(TOWN)));
        aim_at(journey.world(), other, player);
        if is_renamed {
            let former = journey.world().remove_component::<Traveller>(player);
            former.expect("he travels");
            make_traveller(journey.world(), player, "hero");
        }

        aim_at_no_one(&mut journey, guard);

        assert!(!aims_after_a_patch(&mut journey), "renamed: {is_renamed}");
    }
}
