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

//! Imprints a zone and the game share: a player nested in a stamp of the level, and one the
//! player carried off without all its parts.

use std::collections::HashMap;
use std::sync::Arc;

use khora_core::ecs::PersistentId;
use khora_core::scene::SceneFile;
use khora_data::ecs::{Imprint, Member};
use khora_data::scene::{lay_stamp, read_scene_file};
use khora_io::zones::ZoneStage;

use super::rig::{make_traveller, stand, zone_of_level, Journey, Stamps};
use crate::stamped_project::{asset, edited, rename, stamp_bytes, StampedProject, TOWER, TURRET};

const WOOD: &str = "levels/wood.kscene";

/// Returns the project's turret and tower stamps, as an author lays them.
fn both_stamps(journey: &Journey) -> Arc<Stamps> {
    let read = |path: &str| {
        let file = SceneFile::from_bytes(&journey.project.read(path)).expect("a stamp's file");
        (
            asset(path),
            read_scene_file(&file).expect("the stamp reads"),
        )
    };
    Arc::new(Stamps(HashMap::from([TURRET, TOWER].map(read))))
}

/// A game whose wood holds a tower, the turret nested in its stamp a traveller called "player".
fn player_in_a_tower() -> Journey {
    let project = StampedProject::new();
    let root = project.turret.root;
    let player = edited(&project.turret.record, |world| {
        let body = world.entity_with_id(root).expect("the root");
        make_traveller(world, body, "player");
    });
    project.write(TURRET, &stamp_bytes(&player));
    let journey = Journey::over(project);
    let stamps = both_stamps(&journey);
    journey.levels.author_with(WOOD, stamps.clone(), |world| {
        lay_stamp(world, asset(TOWER), &*stamps).expect("the tower is laid");
    });
    journey
}

/// **The parts of a stamped player are known within the player**, though its imprint was part
/// of another's.
#[test]
fn a_player_nested_in_a_stamp_keeps_its_parts() {
    let mut journey = player_in_a_tower();
    let form = [journey.project.turret.barrel, journey.project.turret.sight];

    journey.arrive(WOOD);

    let known = PersistentId::named("traveller:player");
    let player = journey.engine.live(known).expect("the player is there");
    let world = &journey.engine.world;
    let stamp = asset(TURRET);
    assert_eq!(world.get::<Imprint>(player), Some(&Imprint { stamp }));
    assert!(world.get::<Member>(player).is_none(), "the tower is left");
    let parts = ["Barrel", "Sight"].map(|name| journey.the(name));
    let known = form.map(|part| journey.engine.live(PersistentId::within(known, part)));
    assert_eq!(known, parts.map(Some));
}

/// **A player nested in a stamp follows its own stamp** once let off, each part once.
#[test]
fn a_player_nested_in_a_stamp_follows_its_stamp() {
    let mut journey = player_in_a_tower();
    let barrel = journey.project.turret.barrel;
    journey.arrive(WOOD);
    let entities = journey.engine.world.entity_count();

    let file = SceneFile::from_bytes(&journey.project.read(TURRET)).expect("a file");
    let record = read_scene_file(&file).expect("reads");
    let newer = edited(&record, |world| rename(world, barrel, "Long barrel"));
    journey.project.write(TURRET, &stamp_bytes(&newer));
    journey.engine.announce(TURRET);
    journey.settle();

    assert_eq!(journey.engine.imprint_problems(), []);
    assert_eq!(journey.engine.world.entity_count(), entities);
    assert!(journey.called("Barrel").is_empty());
    journey.the("Long barrel");
}

/// **A part left in the zone by an imprint the player carried off is found again** where it was.
#[test]
fn a_part_left_behind_by_an_imprint_carried_off_is_found_again() {
    for sheets_wait in [false, true] {
        let mut journey = Journey::new();
        journey.author_a_turret(WOOD);
        let player = stand(journey.world(), "Player", 0.0);
        make_traveller(journey.world(), player, "player");
        journey.arrive(WOOD);
        let [turret, barrel] = ["Turret", "Barrel"].map(|name| journey.the(name));
        journey.world().set_parent(barrel, None);
        journey.walk(barrel, 7.0);
        journey.world().set_parent(turret, Some(player));
        journey.sheets_wait = sheets_wait;

        journey.leave(WOOD);
        assert_eq!(
            journey.stage(zone_of_level(WOOD)),
            Some(ZoneStage::Closed { problem: None })
        );
        journey.arrive(WOOD);

        assert_eq!(journey.x(journey.the("Barrel")), 7.0);
        assert_eq!(journey.the("Turret"), turret);
        journey.leave(WOOD);
        journey.arrive(WOOD);
        assert_eq!(journey.x(journey.the("Barrel")), 7.0);
    }
}
