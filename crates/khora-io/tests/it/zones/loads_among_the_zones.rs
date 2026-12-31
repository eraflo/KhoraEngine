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

//! A saved game loaded while the game goes on: openings filed meanwhile, a return over it, and
//! a load at the call.

use std::sync::Arc;

use khora_core::ecs::ZoneId;
use khora_data::ecs::World;
use khora_data::scene::{GameToOpen, NoStamps, StampRevisions};
use khora_io::scene_loads::SceneLoadHub;
use khora_io::zones::{ZoneStage, ZoneState};

use super::references::{aim_at, aimed_at};
use super::rig::{called, make_traveller, placed, put, stand, zone_of_level, Journey};
use super::saved::{another, file_load, in_the_house, load, save, standing, try_load, HOUSE};
use crate::stamped_project::asset;

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";
const CAVE: &str = "levels/cave.kscene";

const LEFT: ZoneStage = ZoneStage::Closed { problem: None };

/// A game in a wood, its house beside, a town left; the first tree of each was moved.
fn in_the_wood() -> Journey {
    let mut journey = in_the_house(&[WOOD, TOWN, CAVE]);
    for path in [TOWN, WOOD] {
        journey.arrive(path);
        let tree = journey.the_one_of(zone_of_level(path), "Tree 1");
        journey.walk(tree, 10.0);
        if path == TOWN {
            journey.leave(TOWN);
        }
    }
    journey
}

/// **A zone asked for while a game loads opens in the game loaded**, unless that game has it
/// open, or keeps it over another level: it is then as the game left it.
#[test]
fn a_zone_filed_while_the_game_loads() {
    let [wood, town, cave] = [WOOD, TOWN, CAVE].map(zone_of_level);
    // What is asked for, and then: its level, its stage, where its first tree stands.
    let cases = [
        ("free", cave, CAVE, (CAVE, ZoneStage::Open, 1.0)),
        ("open", wood, WOOD, (WOOD, ZoneStage::Open, 10.0)),
        ("open, otherwise", wood, CAVE, (WOOD, ZoneStage::Open, 10.0)),
        ("kept, otherwise", town, CAVE, (TOWN, LEFT, 10.0)),
        ("kept", town, TOWN, (TOWN, ZoneStage::Open, 10.0)),
    ];
    for (case, zone, path, (level, stage, x)) in cases {
        let mut journey = in_the_wood();
        let save = save(&mut journey, Some(HOUSE));
        let mut there = another(&journey);
        let loading = file_load(&mut there, &save, Some(HOUSE));
        let opening = there.try_open(zone, path);
        let opening = opening.unwrap_or_else(|why| panic!("{case}: it is free yet: {why:?}"));

        there.settle();

        there.engine.assert_landed(loading);
        assert!(!there.engine.hub().is_pending(opening), "{case}");
        let level = asset(level);
        let expected = ZoneState { zone, level, stage };
        let states = there.states();
        let held: Vec<_> = states.iter().filter(|state| state.zone == zone).collect();
        assert_eq!(held, [&expected], "{case}");
        if expected.stage == LEFT {
            there.arrive_as(zone, TOWN);
        }
        assert_eq!(there.x(there.the_one_of(zone, "Tree 1")), x, "{case}");
        assert_eq!(there.stage(wood), Some(ZoneStage::Open), "{case}");
        let trees = there.called("Tree 1").len();
        let open = there.states().into_iter();
        let open = open.filter(|state| state.stage == ZoneStage::Open).count();
        assert_eq!(trees, 1 + open, "{case}: one in the house, one in each");
    }
}

/// **Going back to before a game was loaded finds the zones and the sleepers of then**, each
/// under its id, what the game loaded brought gone with it.
#[test]
fn going_back_over_a_load_of_a_game() {
    for sheets_wait in [false, true] {
        let context = format!("sheets wait: {sheets_wait}");
        let mut journey = in_the_wood();
        let save = save(&mut journey, Some(HOUSE));
        let mut there = another(&journey);
        there.sheets_wait = sheets_wait;
        let key = stand(there.world(), "Key", 0.0);
        for path in [CAVE, WOOD] {
            there.arrive(path);
        }
        let door = there.the_one_of(zone_of_level(CAVE), "Tree 2");
        there.walk(door, 30.0);
        aim_at(there.world(), key, door);
        there.leave(CAVE);
        let before = standing(&mut there);
        there.lay_a_checkpoint();

        load(&mut there, &save, Some(HOUSE));
        assert!(there.called("Key").is_empty(), "{context}");
        for _ in 0..200 {
            assert_ne!(there.world().spawn(()), door, "{context}");
        }
        there.arrive(TOWN);
        there.go_back();

        assert_eq!(standing(&mut there), before, "{context}");
        assert_eq!(aimed_at(&there.engine.world, key), door, "{context}");
        assert!(there.world().is_asleep(door), "{context}");
        there.arrive(CAVE);
        assert_eq!(there.the_one_of(zone_of_level(CAVE), "Tree 2"), door);
        assert_eq!(there.x(door), 30.0, "{context}");
    }
}

/// **A damaged save is refused, and the game goes on as it was**, whichever part is damaged.
#[test]
fn a_damaged_save_leaves_the_game_as_it_was() {
    let mut journey = in_the_wood();
    let save = save(&mut journey, Some(HOUSE));
    let mut there = another(&journey);
    stand(there.world(), "Mine", 0.0);
    there.arrive(CAVE);
    let before = standing(&mut there);
    let payload = save.payload.len();
    for eighth in 0..8 {
        let mut damaged = save.clone();
        damaged.payload[eighth * payload / 8] ^= 0x40;

        let outcome = try_load(&mut there, &damaged, Some(HOUSE));

        assert!(outcome.is_err(), "byte {} of it", eighth * payload / 8);
        assert_eq!(standing(&mut there), before);
    }
    load(&mut there, &save, Some(HOUSE));
}

/// Returns where the zones `hub` knows stand.
fn stages(hub: &SceneLoadHub) -> Vec<(ZoneId, ZoneStage)> {
    let states = hub.zones().states().into_iter();
    states.map(|state| (state.zone, state.stage)).collect()
}

/// **A game is loaded at the call in a world no engine runs**, its zones with it, and one that
/// cannot be changes nothing.
#[test]
fn a_game_is_loaded_at_the_call() {
    let [wood, town] = [WOOD, TOWN].map(zone_of_level);
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    journey.levels.edit(WOOD, |world| {
        let player = put(world, 9, "Player", 5.0);
        make_traveller(world, player, "player");
    });
    for path in [WOOD, TOWN] {
        journey.arrive(path);
        let tree = journey.the_one_of(zone_of_level(path), "Tree 1");
        journey.walk(tree, 10.0);
    }
    journey.leave(TOWN);
    let save = save(&mut journey, None);
    let hub = SceneLoadHub::new(Arc::new(StampRevisions::new()));
    let mut world = World::new();
    world.spawn(());
    let levels = &*journey.levels;

    let good = levels.read(WOOD);
    levels.remove(WOOD);
    let refused = hub.load_game(
        &mut world,
        GameToOpen {
            save: &save,
            level: None,
            levels,
            without: &[],
        },
        &NoStamps,
    );
    assert!(refused.is_err());
    assert_eq!((world.entity_count(), stages(&hub)), (1, vec![]));
    levels.write(WOOD, good);
    let read = hub.load_game(
        &mut world,
        GameToOpen {
            save: &save,
            level: None,
            levels,
            without: &[],
        },
        &NoStamps,
    );

    assert!(read.expect("the game loads").is_clean());
    let mut there = stages(&hub);
    there.sort_by_key(|(zone, _)| *zone != wood);
    assert_eq!(there, [(wood, ZoneStage::Open), (town, LEFT)]);
    assert_eq!(world.active_zone(), Some(wood));
    assert_eq!(world.entity_count(), 4);
    let tree = called(&world, "Tree 1")[0];
    assert_eq!(world.get(tree), Some(&placed(10.0)));
    assert_eq!(world.zone_of(called(&world, "Player")[0]), None);
}
