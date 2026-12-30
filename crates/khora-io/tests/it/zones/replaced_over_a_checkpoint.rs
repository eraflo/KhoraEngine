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

//! A world replaced while places sleep, over a checkpoint: they sleep again once it is back there.

use khora_core::ecs::entity::EntityId;
use khora_core::scene::SceneFile;
use khora_data::scene::loading::{LoadKind, SceneSource};
use khora_io::serialization::SerializationService;

use super::references::{aim_at, aimed_at};
use super::replaced::saved_game;
use super::rig::{stand, zone_of_level, Journey};
use crate::checkpoints_over_scene_loads::scene_of;

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// Returns the file `source` holds.
fn file(source: SceneSource) -> SceneFile {
    let SceneSource::Bytes(bytes) = source else {
        panic!("its bytes are at hand");
    };
    SceneFile::from_bytes(&bytes).expect("a scene's file")
}

/// Files `kind`, and waits for it.
fn land(journey: &mut Journey, kind: LoadKind) {
    let ticket = journey.engine.file(kind);
    journey.settle();
    journey.engine.assert_landed(ticket);
}

/// How the world is replaced.
type Replace = fn(&mut Journey);

const REPLACES: [(&str, Replace); 4] = [
    ("a scene at once", |journey| {
        let replaced = SerializationService::new()
            .replace_world(&file(scene_of("Hero")), &mut journey.engine.world);
        replaced.expect("it replaces the world");
    }),
    ("a scene filed", |journey| {
        land(journey, LoadKind::Replace(scene_of("Hero")));
    }),
    ("a game at once", |journey| {
        let LoadKind::Game {
            save,
            level: Some((level, base)),
            ..
        } = saved_game()
        else {
            panic!("a game");
        };
        let (save, base) = (file(save), file(base));
        let world = &mut journey.engine.world;
        let loaded = SerializationService::new().load_game(world, &save, level, &base);
        loaded.expect("the game loads");
    }),
    ("a game filed", |journey| land(journey, saved_game())),
];

/// Makes many entities, and fails if one takes an id of `kept`.
#[track_caller]
fn assert_kept(journey: &mut Journey, kept: &[EntityId], context: &str) {
    for _ in 0..200 {
        let made = journey.world().spawn(());
        assert!(!kept.contains(&made), "{context}: {made:?}");
    }
}

/// **A world replaced forgets its sleepers, and has them again at the checkpoint before**, each
/// under its id: what named them does.
#[test]
fn a_return_before_a_replace_has_the_sleepers_again() {
    for (how, replace) in REPLACES {
        for sheets_wait in [false, true] {
            let context = format!("{how}, sheets wait: {sheets_wait}");
            let mut journey = Journey::with_woods(&[WOOD, TOWN]);
            let key = stand(journey.world(), "Key", 0.0);
            journey.arrive(WOOD);
            journey.arrive(TOWN);
            let [door, far] =
                [WOOD, TOWN].map(|path| journey.the_one_of(zone_of_level(path), "Tree 1"));
            aim_at(journey.world(), key, door);
            aim_at(journey.world(), door, far);
            aim_at(journey.world(), far, key);
            journey.sheets_wait = sheets_wait;
            journey.leave(WOOD);
            journey.leave(TOWN);
            journey.lay_a_checkpoint();

            replace(&mut journey);
            assert_eq!(journey.world().asleep_count(), 0, "{context}");
            assert_kept(&mut journey, &[key, door, far], &context);
            journey.go_back();

            assert_eq!(journey.world().asleep_count(), 6, "{context}");
            assert_kept(&mut journey, &[key, door, far], &context);
            journey.arrive(WOOD);
            journey.arrive(TOWN);
            let world = &journey.engine.world;
            let named = [key, door, far].map(|one| aimed_at(world, one));
            assert_eq!(named, [door, far, key], "{context}");
            assert!(named.iter().all(|one| world.contains(*one)), "{context}");
        }
    }
}
