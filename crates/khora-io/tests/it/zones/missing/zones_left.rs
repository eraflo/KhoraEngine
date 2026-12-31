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

//! A place left whose level holds what is missing, and a mod put back while the game runs.

use khora_core::scene::SceneFile;
use khora_data::scene::loading::LoadKind;
use khora_io::zones::ZoneStage;

use super::super::rig::{zone_of_level, Journey};
use super::super::saved::{file_of, load, loaded, one_of, save, standing, HOUSE};
use super::{
    assert_dormant, assert_whole_once_back, dormant_in, give, going_without, ids, known, part,
    playing_in, try_load_without, without_the_mod, LANTERN, SWORD, TOWN, WOOD,
};
use crate::stamped_project::{asset, bytes, Engine};

const LEFT: ZoneStage = ZoneStage::Closed { problem: None };

/// Returns a game that left the wood, its lantern and its first tree moved; and its save.
fn away_from_the_wood() -> (Journey, SceneFile) {
    let mut journey = playing_in(HOUSE);
    journey.arrive(WOOD);
    let lantern = journey.the("Lantern");
    let gem = part(&journey, lantern, "Gem");
    journey.walk(lantern, 30.0);
    journey.walk(gem, 31.0);
    let tree = one_of(&journey, Some(zone_of_level(WOOD)), "Tree 1");
    journey.walk(tree, 10.0);
    journey.leave(WOOD);
    let file = save(&mut journey, Some(HOUSE));
    (journey, file)
}

/// Fails unless the wood does not open in `there`, for lack of its lantern, and stays left.
#[track_caller]
fn assert_the_wood_is_refused(there: &mut Journey) {
    let before = standing(there);
    let ticket = there.open(WOOD);
    there.settle();
    let outcome = there.engine.hub().take_outcome(ticket);
    let refused = outcome
        .expect("it is done")
        .expect_err("it lacks a lantern");
    assert_eq!(refused.missing(), [asset(LANTERN)]);
    assert_eq!(standing(there), before);
}

/// Moves the wood's first tree to `x`.
fn move_a_tree(game: &mut Journey, x: f32) {
    let tree = one_of(game, Some(zone_of_level(WOOD)), "Tree 1");
    game.walk(tree, x);
}

/// **A place left whose lamp is missing is opened without it once accepted**: it says why until
/// then. Left, opened again and saved, there or left, it is whole once the mod is back.
#[test]
fn a_zone_left_is_opened_without_once_accepted() {
    let wood = zone_of_level(WOOD);
    for is_left in [false, true] {
        let (journey, file) = away_from_the_wood();
        let mut there = without_the_mod(&journey);
        load(&mut there, &file, Some(HOUSE));
        assert_the_wood_is_refused(&mut there);

        there.engine.hub().go_without(&[asset(LANTERN)]);
        there.arrive(WOOD);

        let [keeper] = dormant_in(&there, Some(wood))[..] else {
            panic!("one stands for all the wood lacks");
        };
        assert_dormant(&there, known(&there, keeper), LANTERN);
        let mut all_along = loaded(&journey, &file, Some(HOUSE));
        all_along.arrive(WOOD);
        for game in [&mut there, &mut all_along] {
            let tree = one_of(game, Some(wood), "Tree 1");
            assert_eq!(game.x(tree), 10.0);
            move_a_tree(game, 50.0);
            // What was accepted once is, each time it opens.
            game.leave(WOOD);
            game.arrive(WOOD);
            move_a_tree(game, 51.0);
            if is_left {
                game.leave(WOOD);
            }
        }
        let context = format!("left: {is_left}");
        assert_whole_once_back(&journey, [there, all_along], HOUSE, &context);
    }
}

/// **What a load went without, the places opened after it go without**, unasked.
#[test]
fn what_a_load_went_without_is_accepted_for_the_places_opened_later() {
    let mut journey = playing_in(HOUSE);
    let crate_ = journey.the("Crate");
    give(&mut journey, LANTERN, crate_);
    journey.arrive(WOOD);
    journey.leave(WOOD);
    let file = save(&mut journey, Some(HOUSE));

    let (mut there, _) = going_without(&journey, &file, HOUSE);

    there.arrive(WOOD);
    assert_eq!(dormant_in(&there, Some(zone_of_level(WOOD))).len(), 1);
}

/// **Another game or level goes without nothing**: what the former one had accepted is asked for
/// again.
#[test]
fn another_game_goes_without_nothing() {
    let (journey, file) = away_from_the_wood();
    for is_a_game in [true, false] {
        let mut there = without_the_mod(&journey);
        load(&mut there, &file, Some(HOUSE));
        there.engine.hub().go_without(&[asset(LANTERN)]);
        there.arrive(WOOD);

        if is_a_game {
            load(&mut there, &file, Some(HOUSE));
            assert_eq!(there.stage(zone_of_level(WOOD)), Some(LEFT));
        } else {
            let house = file_of(&there.levels, HOUSE);
            let ticket = there.engine.file(LoadKind::Replace(bytes(&house)));
            there.settle();
            there.engine.assert_landed(ticket);
        }

        assert_the_wood_is_refused(&mut there);
    }
}

/// **A mod put back while the game runs changes nothing before a load**: what is dormant stays so,
/// and the saves made meanwhile are right.
#[test]
fn a_mod_back_while_playing_changes_nothing_before_a_load() {
    let mut journey = playing_in(HOUSE);
    let crate_ = journey.the("Crate");
    let sword = give(&mut journey, SWORD, crate_);
    journey.walk(sword, 5.0);
    for path in [TOWN, WOOD] {
        journey.arrive(path);
    }
    let lantern = journey.the("Lantern");
    journey.walk(lantern, 30.0);
    let sword = known(&journey, sword);
    let file = save(&mut journey, Some(HOUSE));
    for reopens in [false, true] {
        let mut there = without_the_mod(&journey);
        // Damaged until then: the project knows the files.
        for path in [LANTERN, SWORD] {
            there.project.write(path, b"a shopping list");
        }
        there.engine = Engine::over(&there.project);
        let accepted = ids(&[LANTERN, SWORD]);
        let read = try_load_without(&mut there, &file, HOUSE, &accepted);
        read.unwrap_or_else(|error| panic!("it loads without: {error}"));

        for path in [LANTERN, SWORD] {
            there.project.write(path, &journey.project.read(path));
            there.engine.announce(path);
        }
        there.settle();

        assert_dormant(&there, sword, SWORD);
        assert_eq!(dormant_in(&there, Some(zone_of_level(WOOD))).len(), 1);
        assert!(there.called("Lantern").is_empty());
        let mut all_along = loaded(&journey, &file, Some(HOUSE));
        for game in [&mut there, &mut all_along] {
            if reopens {
                game.leave(WOOD);
                game.arrive(WOOD);
            }
            move_a_tree(game, 50.0);
        }
        let context = format!("the wood opened again: {reopens}");
        assert_whole_once_back(&journey, [there, all_along], HOUSE, &context);
    }
}
