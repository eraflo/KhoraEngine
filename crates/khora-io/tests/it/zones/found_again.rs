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

//! A game of several levels, saved and loaded in another run: each place is found as it was.

use khora_core::ecs::ZoneId;
use khora_core::scene::SerializationGoal;
use khora_data::ecs::Parent;
use khora_data::scene::SheetKey;
use khora_io::serialization::SerializationServiceError;
use khora_io::zones::ZoneStage;

use super::rig::{make_traveller, put, stand, zone_of_level, Journey};
use super::saved::{
    another, assert_played, assert_same_game, everyone, in_the_house, load, loaded, one_of, parts,
    play_in, save, save_for, try_load, HOUSE,
};
use crate::stamped_project::asset;

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";
const CAVE: &str = "levels/cave.kscene";
const HARBOUR: &str = "levels/harbour.kscene";

const LEFT: Option<ZoneStage> = Some(ZoneStage::Closed { problem: None });

/// A game that played in its house, in a town it left, and in a cave and a wood it is in, the
/// wood the active one though the cave was opened first.
fn everywhere() -> Journey {
    let mut journey = in_the_house(&[WOOD, TOWN, CAVE]);
    play_in(&mut journey, None);
    for path in [TOWN, CAVE, WOOD] {
        journey.arrive(path);
        play_in(&mut journey, Some(zone_of_level(path)));
        if path == TOWN {
            journey.leave(TOWN);
        }
    }
    journey.world().set_active_zone(Some(zone_of_level(WOOD)));
    journey
}

/// Returns the zones of the game of `journey` as its save lists them, and whether each is open.
fn as_opened(journey: &mut Journey, own: Option<&str>) -> Vec<(ZoneId, bool)> {
    let save = parts(&save(journey, own));
    let zones = save.zones.iter();
    zones.map(|saved| (saved.zone, saved.is_open)).collect()
}

/// **A game of several places is found again in another run**: who is in each, what was moved,
/// made, destroyed, put on and off, which zones are open and in what order, and the one left.
#[test]
fn a_game_of_three_places_is_found_again() {
    let [wood, town, cave] = [WOOD, TOWN, CAVE].map(zone_of_level);
    for sheets_wait in [false, true] {
        let context = format!("sheets wait: {sheets_wait}");
        let mut journey = everywhere();
        journey.sheets_wait = sheets_wait;
        let save = save(&mut journey, Some(HOUSE));

        let mut again = loaded(&journey, &save, Some(HOUSE));

        assert_same_game(&mut again, &mut journey, &context);
        for zone in [None, Some(cave), Some(wood)] {
            assert_played(&again, zone);
        }
        assert_eq!(again.stage(town), LEFT, "{context}");
        assert_eq!(again.engine.world.active_zone(), Some(wood), "{context}");
        let zones = [(cave, true), (wood, true), (town, false)];
        assert_eq!(as_opened(&mut again, Some(HOUSE)), zones, "{context}");
        for game in [&mut journey, &mut again] {
            game.arrive(TOWN);
            assert_played(game, Some(town));
            // The active one left, the oldest open takes its place.
            game.leave(WOOD);
            assert_eq!(game.engine.world.active_zone(), Some(cave), "{context}");
        }
        assert_same_game(&mut again, &mut journey, &context);
    }
}

/// **A game loaded in the place of another leaves nothing of it**, and is the one saved.
#[test]
fn a_game_loaded_over_another_leaves_nothing_of_it() {
    let mut journey = everywhere();
    let save = save(&mut journey, Some(HOUSE));
    let mut there = another(&journey);
    stand(there.world(), "Mine", 0.0);
    for path in [WOOD, TOWN] {
        there.arrive(path);
        let felled = there.the_one_of(zone_of_level(path), "Tree 3");
        assert!(there.world().despawn(felled));
    }
    there.leave(WOOD);

    load(&mut there, &save, Some(HOUSE));

    assert_same_game(&mut there, &mut journey, "over another");
    assert!(there.called("Mine").is_empty());
    there.arrive(TOWN);
    assert_played(&there, Some(zone_of_level(TOWN)));
}

/// **A game all in zones is saved and loaded over no level of its own**, what it made of no
/// zone with it; one that has a level names it.
#[test]
fn a_game_all_in_zones_needs_no_level() {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    let loot = stand(journey.world(), "Loot", 7.0);
    for path in [WOOD, TOWN] {
        journey.arrive(path);
        let tree = journey.the_one_of(zone_of_level(path), "Tree 1");
        journey.walk(tree, 10.0);
    }
    journey.leave(TOWN);
    let save = save(&mut journey, None);
    assert_eq!(parts(&save).level, None);

    let mut again = loaded(&journey, &save, None);

    assert_same_game(&mut again, &mut journey, "no level");
    assert_eq!(again.x(again.the("Loot")), journey.x(loot));
    again.arrive(TOWN);
    let tree = again.the_one_of(zone_of_level(TOWN), "Tree 1");
    assert_eq!(again.x(tree), 10.0);

    let mut housed = in_the_house(&[WOOD]);
    housed.arrive(WOOD);
    let save = super::saved::save(&mut housed, Some(HOUSE));
    assert_eq!(parts(&save).level, Some(asset(HOUSE)));
    let mut again = loaded(&housed, &save, Some(HOUSE));
    assert_same_game(&mut again, &mut housed, "a house");
    one_of(&again, None, "Tree 1");
}

/// **A save is not laid over a level it was not taken over**: neither another, nor one for a
/// game that has none, nor none for one that has.
#[test]
fn a_save_is_refused_over_a_level_that_is_not_its_own() {
    let mut journey = in_the_house(&[WOOD, TOWN]);
    journey.arrive(WOOD);
    let housed = save(&mut journey, Some(HOUSE));
    let mut roaming = Journey::with_woods(&[WOOD]);
    roaming.arrive(WOOD);
    let homeless = save(&mut roaming, None);
    let cases = [
        (&housed, Some(HOUSE), Some(TOWN)),
        (&housed, Some(HOUSE), None),
        (&homeless, None, Some(HOUSE)),
    ];
    for (save, own, given) in cases {
        let mut there = another(&journey);
        stand(there.world(), "Mine", 0.0);
        let before = everyone(&mut there);

        let refused = try_load(&mut there, save, given);

        let Err(SerializationServiceError::OtherLevel { saved, loaded }) = refused else {
            panic!("{own:?} over {given:?}: {refused:?}");
        };
        assert_eq!((saved, loaded), (own.map(asset), given.map(asset)));
        assert_eq!(everyone(&mut there), before);
        assert_eq!(there.states(), []);
    }
}

/// **A player at the wheel of a zone's boat is saved there**, one the level brought and one
/// the game made alike: aboard after a load, once, and let off as the boat leaves.
#[test]
fn a_player_at_the_wheel_is_saved_there() {
    let harbour = zone_of_level(HARBOUR);
    for of_the_level in [false, true] {
        let context = format!("brought by the level: {of_the_level}");
        let mut journey = Journey::new();
        journey.levels.author(HARBOUR, |world| {
            put(world, 1, "Boat", 10.0);
            if of_the_level {
                let player = put(world, 2, "Player", 0.0);
                make_traveller(world, player, "player");
            }
        });
        if !of_the_level {
            let player = stand(journey.world(), "Player", 0.0);
            make_traveller(journey.world(), player, "player");
        }
        journey.arrive(HARBOUR);
        let [boat, player] = ["Boat", "Player"].map(|name| journey.the(name));
        let bag = stand(journey.world(), "Bag", 0.5);
        assert!(journey.world().set_parent(bag, Some(player)));
        journey.walk(player, 3.0);
        assert!(journey.world().set_parent(player, Some(boat)));
        journey.frame();
        assert_eq!(journey.engine.world.zone_of(player), Some(harbour));
        let save = save(&mut journey, None);

        let mut again = loaded(&journey, &save, None);

        assert_same_game(&mut again, &mut journey, &context);
        let [boat, player, bag] = ["Boat", "Player", "Bag"].map(|name| again.the(name));
        let world = &again.engine.world;
        let above = [player, bag].map(|one| world.get::<Parent>(one).map(|above| above.0));
        assert_eq!(above, [Some(boat), Some(player)], "{context}");
        let zones = [player, bag].map(|one| world.zone_of(one));
        assert_eq!(zones, [Some(harbour); 2], "{context}");
        assert_eq!(again.x(player), 3.0, "{context}");
        again.leave(HARBOUR);
        assert_eq!(again.engine.world.zone_of(player), None, "{context}");
        assert_eq!(again.x(again.the("Player")), 13.0, "{context}");
    }
}

/// **A game is found the same whatever it was written for**: fastest, smallest, or to be read.
#[test]
fn a_save_reads_the_same_in_every_encoding() {
    let goals = [
        SerializationGoal::FastestLoad,
        SerializationGoal::SmallestFileSize,
        SerializationGoal::HumanReadableDebug,
        SerializationGoal::LongTermStability,
        SerializationGoal::EditorInterchange,
    ];
    let town = zone_of_level(TOWN);
    for goal in goals {
        let context = format!("{goal:?}");
        let mut journey = everywhere();
        let save = save_for(&mut journey, Some(HOUSE), goal);
        let all = [SheetKey::Game, SheetKey::Zone(town)];
        let save_parts = parts(&save);
        assert!(all.iter().all(|key| save_parts.sheet(*key).is_some()));

        let mut again = loaded(&journey, &save, Some(HOUSE));

        assert_same_game(&mut again, &mut journey, &context);
        for game in [&mut journey, &mut again] {
            game.arrive(TOWN);
        }
        assert_same_game(&mut again, &mut journey, &context);
        assert_played(&again, Some(town));
    }
}

/// **A player who died before the save stays dead after a load**: no level opened then brings
/// it, neither its own nor one never entered. One who lives is there once.
#[test]
fn a_dead_player_stays_dead_after_a_load() {
    for is_dead in [true, false] {
        let mut journey = Journey::with_woods(&[WOOD, TOWN]);
        for path in [WOOD, TOWN] {
            journey.levels.edit(path, |world| {
                let player = put(world, 9, "Player", 5.0);
                make_traveller(world, player, "player");
            });
        }
        journey.arrive(WOOD);
        let player = journey.the("Player");
        if is_dead {
            assert!(journey.world().despawn(player));
        }
        let save = save(&mut journey, None);

        let mut again = loaded(&journey, &save, None);

        let players = usize::from(!is_dead);
        assert_eq!(again.called("Player").len(), players);
        again.arrive(TOWN);
        assert_eq!(again.called("Player").len(), players);
        again.leave(WOOD);
        again.arrive(WOOD);
        assert_eq!(again.called("Player").len(), players);
    }
}
