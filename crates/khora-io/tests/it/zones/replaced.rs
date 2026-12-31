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

//! Another scene or a saved game in the zones' place: none of them is left.

use std::sync::Arc;

use khora_core::scene::SerializationGoal;
use khora_data::ecs::World;
use khora_data::scene::loading::{LoadKind, SceneSource};
use khora_io::levels::NoLevels;
use khora_io::serialization::SerializationService;

use super::rig::{make_traveller, put, stand, zone_of_level, Journey};
use crate::checkpoints_over_scene_loads::scene_of;
use crate::stamped_project::{asset, bytes};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// Returns a game saved over a level of its own, in which "Loot" was made.
pub(super) fn saved_game() -> LoadKind {
    let service = SerializationService::new();
    let level = asset("levels/house.kscene");
    let mut world = World::new();
    put(&mut world, 1, "House", 1.0);
    let base = service
        .save_world(&world, SerializationGoal::EditorInterchange)
        .expect("the level saves");
    stand(&mut world, "Loot", 2.0);
    let save = service
        .save_game(&world, level, &base, SerializationGoal::EditorInterchange)
        .expect("the game saves");
    LoadKind::Game {
        save: bytes(&save),
        level: Some((level, bytes(&base))),
        levels: Arc::new(NoLevels),
        without: Vec::new(),
    }
}

/// A game with a wood open where a tree was moved, a town left, and a player met.
fn on_the_road() -> Journey {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    journey.levels.edit(WOOD, |world| {
        let player = put(world, 9, "Player", 5.0);
        make_traveller(world, player, "player");
    });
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

/// **A scene or a game loaded in the world's place forgets every zone**: those open, those
/// left, and the travellers met. A level opened then is as its author left it.
#[test]
fn a_level_replaced_forgets_the_zones() {
    let others = [
        (LoadKind::Replace(scene_of("New")), vec!["New"]),
        (saved_game(), vec!["House", "Loot"]),
    ];
    for (other, there) in others {
        let mut journey = on_the_road();
        let ticket = journey.engine.file(other);
        journey.settle();
        journey.engine.assert_landed(ticket);

        assert_eq!(journey.states(), []);
        assert_eq!(journey.engine.world.active_zone(), None);
        assert_eq!(journey.engine.world.entity_count(), there.len());
        for name in there {
            let one = journey.the(name);
            assert_eq!(journey.engine.world.zone_of(one), None);
        }

        journey.arrive_as(zone_of_level(TOWN), WOOD);
        assert_eq!(journey.x(journey.the("Tree 1")), 1.0);
        journey.the("Player");
    }
}

/// **A scene that fails to load forgets nothing.**
#[test]
fn a_replace_that_fails_forgets_nothing() {
    let mut journey = on_the_road();
    let before = (journey.states(), journey.engine.world.entity_count());

    let broken = SceneSource::Bytes(b"not a scene".as_slice().into());
    let ticket = journey.engine.file(LoadKind::Replace(broken));
    journey.settle();

    let outcome = journey.engine.hub().take_outcome(ticket);
    assert!(outcome.is_some_and(|outcome| outcome.is_err()));
    let after = (journey.states(), journey.engine.world.entity_count());
    assert_eq!(after, before);
    journey.leave(WOOD);
    journey.arrive(TOWN);
    assert_eq!(journey.x(journey.the("Tree 1")), 10.0);
}

/// **A zone opens in its turn**: over the scene filed before it, and gone with the one filed
/// after.
#[test]
fn a_zone_lands_in_its_turn_among_the_loads() {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    let first = journey.open(WOOD);
    let scene = journey.engine.file(LoadKind::Replace(scene_of("New")));
    let last = journey.open(TOWN);
    journey.settle();

    for ticket in [first, scene, last] {
        journey.engine.assert_landed(ticket);
    }
    let states = journey.states();
    let zones: Vec<_> = states.iter().map(|state| state.zone).collect();
    assert_eq!(zones, [zone_of_level(TOWN)]);
    journey.the("New");
    assert_eq!(journey.engine.world.entity_count(), 4);
    let active = journey.engine.world.active_zone();
    assert_eq!(active, Some(zone_of_level(TOWN)));
}

/// **A scene added beside the zones forgets none**.
#[test]
fn a_scene_added_forgets_no_zone() {
    let mut journey = on_the_road();
    let before = journey.states();

    let ticket = journey.engine.file(LoadKind::Add(scene_of("Added")));
    journey.settle();

    journey.engine.assert_landed(ticket);
    assert_eq!(journey.states(), before);
    journey.the("Added");
}
