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

//! Who was in a level that is missing and does not belong to it: they are let off, once.

use khora_io::zones::ZoneStage;

use super::super::authors::{above, carry};
use super::super::rig::{make_traveller, put, zone_of_level};
use super::super::saved::{loaded, one_of, save, HOUSE};
use super::{
    assert_dormant, assert_same, give, going_without, known, playing_in, reopen, start,
    with_the_mod, DUNGEON, SWORD, TOWN,
};
use crate::stamped_project::asset;

/// **The player is let off a level that is missing**, with all they carry, the mod's too: they
/// stand among the roots, the level is one left, and once it is back they are there once.
#[test]
fn the_player_is_let_off_a_level_that_is_missing() {
    let dungeon = zone_of_level(DUNGEON);
    for is_alone in [false, true] {
        let context = format!("the dungeon is the one zone open: {is_alone}");
        let mut journey = playing_in(HOUSE);
        let bag = journey.the("Bag");
        let sword = give(&mut journey, SWORD, bag);
        let sword = known(&journey, sword);
        if !is_alone {
            journey.arrive(TOWN);
        }
        journey.arrive(DUNGEON);
        journey.world().set_active_zone(Some(dungeon));
        let boat = journey.the_one_of(dungeon, "Tree 1");
        journey.walk(boat, 10.0);
        let player = journey.the("Player");
        assert!(journey.world().set_parent(player, Some(boat)));
        assert_eq!(journey.engine.world.zone_of(player), Some(dungeon));
        let file = save(&mut journey, Some(HOUSE));

        let (mut there, _) = going_without(&journey, &file, HOUSE);

        let [player, bag] = ["Player", "Bag"].map(|name| there.the(name));
        assert_eq!(above(&there, player), None, "{context}");
        assert_eq!(there.engine.world.zone_of(player), None, "{context}");
        assert_eq!(above(&there, bag), Some(player), "{context}");
        let asleep = assert_dormant(&there, sword, SWORD);
        assert_eq!(above(&there, asleep), Some(bag), "{context}");
        let left = Some(ZoneStage::Closed { problem: None });
        assert_eq!(there.stage(dungeon), left, "{context}");
        let active = (!is_alone).then(|| zone_of_level(TOWN));
        assert_eq!(there.engine.world.active_zone(), active, "{context}");
        let states = there.states();
        assert!(states.iter().any(|state| state.level == asset(DUNGEON)));

        let since = save(&mut there, Some(HOUSE));
        let mut back = loaded(&journey, &since, Some(HOUSE));
        back.the("Player");
        reopen(&mut back);
        // With the mod all along, the level was left and opened again.
        journey.leave(DUNGEON);
        journey.arrive(DUNGEON);
        for game in [&mut back, &mut journey] {
            let player = game.the("Player");
            game.walk(player, 0.0);
        }
        assert_same(&mut back, &mut journey, &context);
    }
}

/// **One that the missing level brought and that left it is there still**, and that level brings
/// no second once it is back.
#[test]
fn one_the_missing_level_brought_is_there_once() {
    let journey = with_the_mod();
    journey.levels.edit(DUNGEON, |world| {
        let horse = put(world, 9, "Horse", 9.0);
        make_traveller(world, horse, "horse");
    });
    let mut journey = start(journey, HOUSE);
    for path in [TOWN, DUNGEON] {
        journey.arrive(path);
    }
    let town = Some(zone_of_level(TOWN));
    let horse = journey.the("Horse");
    carry(&mut journey, horse, town);
    journey.walk(horse, 40.0);
    let tree = one_of(&journey, town, "Tree 3");
    assert!(journey.world().set_parent(horse, Some(tree)));
    let file = save(&mut journey, Some(HOUSE));

    let (mut there, _) = going_without(&journey, &file, HOUSE);

    let horse = there.the("Horse");
    assert_eq!(there.x(horse), 40.0);
    assert_eq!(above(&there, horse), Some(one_of(&there, town, "Tree 3")));
    let since = save(&mut there, Some(HOUSE));
    let mut back = loaded(&journey, &since, Some(HOUSE));
    reopen(&mut back);
    assert_same(&mut back, &mut journey, "the horse");
}
