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

//! Whom one that left its level aims at, as its author says since the save.

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use super::authors::{
    arrive_told, authored, carry, known_in, live, put_player, reloaded, traveller,
};
use super::references::{aim_at, aimed_at};
use super::rig::{put, stand, zone_of_level, Journey};
use super::saved::{assert_same_game, save};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// Those of the wood that left it: the player, 9, and a crate, 20, by what they are known by.
fn holders() -> [(u64, PersistentId); 2] {
    [(9, traveller("player")), (20, known_in(WOOD, 20))]
}

/// Returns a game in a wood and a town, the wood's player walking free and its crate in the
/// town; a key of the game aims at the wood's first tree.
fn with_two_gone() -> Journey {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    journey.levels.edit(WOOD, |world| {
        let player = put_player(world);
        let bag = put(world, 10, "Bag", 0.5);
        assert!(world.set_parent(bag, Some(player)));
        put(world, 20, "Crate", 20.0);
    });
    let key = stand(journey.world(), "Key", 0.0);
    for path in [WOOD, TOWN] {
        journey.arrive(path);
    }
    let gone = journey.the("Crate");
    carry(&mut journey, gone, Some(zone_of_level(TOWN)));
    let door = live(&journey, known_in(WOOD, 1));
    aim_at(journey.world(), key, door);
    journey
}

/// Has the author make those that left aim at the entity `n` of the wood.
fn aim_all_at(journey: &Journey, n: u64) {
    journey.levels.edit(WOOD, |world| {
        for (holder, _) in holders() {
            let [holder, whom] = [holder, n].map(|n| authored(world, n));
            aim_at(world, holder, whom);
        }
    });
}

/// Returns whom each of those that left aims at.
#[track_caller]
fn aims(journey: &Journey) -> [EntityId; 2] {
    let world = &journey.engine.world;
    holders().map(|(_, holder)| aimed_at(world, live(journey, holder)))
}

/// **What an author has one that left aim at in its level is found**: one alive there, and still
/// so after another save.
#[test]
fn an_authors_new_reference_is_followed() {
    let mut journey = with_two_gone();
    let file = save(&mut journey, None);
    aim_all_at(&journey, 2);

    let (mut again, _) = reloaded(&journey, &file, None);

    let tree = live(&again, known_in(WOOD, 2));
    assert_eq!(aims(&again), [tree; 2]);
    let file = save(&mut again, None);
    let (mut last, report) = reloaded(&again, &file, None);
    assert_eq!(report.entries, []);
    assert_same_game(&mut last, &mut again, "aiming as the author said");
}

/// **One asleep with its level is aimed at asleep**, and is that one once awake.
#[test]
fn an_authors_new_reference_to_one_asleep_is_followed() {
    let mut journey = with_two_gone();
    journey.leave(WOOD);
    let file = save(&mut journey, None);
    aim_all_at(&journey, 1);

    let (mut again, _) = reloaded(&journey, &file, None);

    let door = aimed_at(&again.engine.world, again.the("Key"));
    assert!(again.world().is_asleep(door), "the key names it");
    assert_eq!(aims(&again), [door; 2]);
    again.arrive(WOOD);
    assert_eq!(live(&again, known_in(WOOD, 1)), door);
    assert_eq!(aims(&again), [door; 2]);
}

/// **One the player destroyed is aimed at by no one**, whatever an author says of it since.
#[test]
fn an_authors_new_reference_to_one_gone_names_no_one() {
    let mut journey = with_two_gone();
    let felled = live(&journey, known_in(WOOD, 2));
    assert!(journey.world().despawn(felled));
    let file = save(&mut journey, None);
    aim_all_at(&journey, 2);

    let (again, _) = reloaded(&journey, &file, None);

    assert_eq!(again.engine.live(known_in(WOOD, 2)), None);
    for whom in aims(&again) {
        let world = &again.engine.world;
        assert!(!world.contains(whom) && !world.is_asleep(whom));
    }
}

/// **One that left with another aims at it there**: the player's bag, wherever it is carried.
#[test]
fn an_authors_new_reference_to_one_that_left_too_is_followed() {
    for is_wood_left in [false, true] {
        let mut journey = with_two_gone();
        if is_wood_left {
            journey.leave(WOOD);
        }
        let file = save(&mut journey, None);
        aim_all_at(&journey, 10);

        let (again, _) = reloaded(&journey, &file, None);

        let bag = PersistentId::within(traveller("player"), PersistentId::authored(10));
        let bag = live(&again, bag);
        assert_eq!(aims(&again), [bag; 2], "the wood left: {is_wood_left}");
    }
}

/// **Whom the player had a guard aim at instead of one dead is no disagreement**: no author
/// changed anything, and nothing is told.
#[test]
fn an_aim_turned_from_one_dead_is_no_disagreement() {
    for is_wood_left in [false, true] {
        let mut journey = Journey::with_woods(&[WOOD]);
        journey.levels.edit(WOOD, |world| {
            let player = put_player(world);
            let guard = authored(world, 1);
            aim_at(world, guard, player);
        });
        journey.arrive(WOOD);
        let [player, guard, other] = ["Player", "Tree 1", "Tree 2"].map(|name| journey.the(name));
        let world = journey.world();
        assert!(world.despawn(player));
        let key = world.components().key_named("Aim").expect("declared");
        assert!(world.remove_component_by_key(guard, key));
        aim_at(world, guard, other);
        if is_wood_left {
            journey.leave(WOOD);
        }
        let file = save(&mut journey, None);

        let (mut again, mut report) = reloaded(&journey, &file, None);
        if is_wood_left {
            report = arrive_told(&mut again, WOOD);
        }

        assert_eq!(report.entries, [], "the wood left: {is_wood_left}");
        let [guard, other] = [1, 2].map(|n| live(&again, known_in(WOOD, n)));
        assert_eq!(aimed_at(&again.engine.world, guard), other);
    }
}
