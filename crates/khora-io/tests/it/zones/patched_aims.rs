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

//! Whom one that left its level aimed at, when only the game's way of naming them moved: its
//! author's new aim is followed, as for one that stayed.

use khora_core::ecs::PersistentId;
use khora_data::ecs::World;

use super::authors::{authored, carry, known_in, live, put_player, reloaded};
use super::references::{aim_at, aimed_at};
use super::rig::{zone_of_level, Journey};
use super::saved::{in_the_house, one_of, save, start_in_the_house, HOUSE};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// Has the first tree of a level aim at the player it is given.
fn aim_at_a_player(world: &mut World) {
    let player = put_player(world);
    let tree = authored(world, 1);
    aim_at(world, tree, player);
}

/// Has the first tree of a level aim at the second.
fn aim_at_a_tree(world: &mut World) {
    let [tree, other] = [1, 2].map(|n| authored(world, n));
    let key = world.components().key_named("Aim").expect("declared");
    assert!(world.remove_component_by_key(tree, key));
    aim_at(world, tree, other);
}

/// **An aim at a player who died is no aim of the player's**: the author's new one is followed,
/// nothing told, by a tree that stayed and by one taken elsewhere.
#[test]
fn an_authors_new_aim_replaces_one_at_the_dead() {
    let [tree, other] = [1, 2].map(|n| known_in(WOOD, n));
    for is_taken in [false, true] {
        let mut journey = Journey::with_woods(&[WOOD, TOWN]);
        journey.levels.edit(WOOD, aim_at_a_player);
        for path in [WOOD, TOWN] {
            journey.arrive(path);
        }
        if is_taken {
            let tree = live(&journey, tree);
            carry(&mut journey, tree, Some(zone_of_level(TOWN)));
        }
        let player = journey.the("Player");
        assert!(journey.world().despawn(player));
        let file = save(&mut journey, None);
        journey.levels.edit(WOOD, aim_at_a_tree);

        let (again, report) = reloaded(&journey, &file, None);

        let [tree, other] = [tree, other].map(|one| live(&again, one));
        let aimed = aimed_at(&again.engine.world, tree);
        assert_eq!(aimed, other, "taken: {is_taken}, {report:?}");
        assert_eq!(report.entries, [], "taken: {is_taken}");
    }
}

/// **An aim at the player of the house is the same one from a zone**: the author's new one is
/// followed, nothing told, by a tree that stayed and by one taken to the wood.
#[test]
fn an_authors_new_aim_replaces_one_at_the_player_of_the_house() {
    let [tree, other] = [1, 2].map(PersistentId::authored);
    for is_taken in [false, true] {
        let mut journey = in_the_house(&[WOOD]);
        journey.levels.edit(HOUSE, aim_at_a_player);
        start_in_the_house(&mut journey);
        journey.arrive(WOOD);
        if is_taken {
            let tree = one_of(&journey, None, "Tree 1");
            carry(&mut journey, tree, Some(zone_of_level(WOOD)));
        }
        let file = save(&mut journey, Some(HOUSE));
        journey.levels.edit(HOUSE, aim_at_a_tree);

        let (again, report) = reloaded(&journey, &file, Some(HOUSE));

        let [tree, other] = [tree, other].map(|one| live(&again, one));
        let aimed = aimed_at(&again.engine.world, tree);
        assert_eq!(aimed, other, "taken: {is_taken}, {report:?}");
        assert_eq!(report.entries, [], "taken: {is_taken}");
    }
}
