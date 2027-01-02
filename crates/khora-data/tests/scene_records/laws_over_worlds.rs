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

//! What holds of every game save, whatever play did and whatever became of the
//! level since: checked over random worlds, their imprints and their scripts' components.

use khora_core::asset::AssetUUID;
use khora_core::math::Vec3;
use khora_data::ecs::{Light, Name, Transform};
use khora_data::scene::record::{ReportEntry, ReportKind};
use khora_data::scene::{
    capture_save, compose_reporting, expand, lay_stamp, lay_stamp_at, prepare_game, read_save_file,
    write_save_file, SaveRecord,
};

use super::declared_components::assert_same_rows;
use super::edits_over_domains::{
    assert_came_back, declare_patrol, edit, edited_world, Lcg, PATROL,
};
use super::stamp_sample::{edited, entity, id, open, save, turret, Library, Turret, TURRET};
use super::*;

/// How many random games each law is checked on.
const GAMES: u64 = 40;

/// A random level, and the game started from it.
struct Game {
    rng: Lcg,
    turret: Turret,
    stamp: AssetUUID,
    library: Library,
    /// The level as its file reads, its imprints expanded.
    level: SceneRecord,
    /// The scene the level is expanded from.
    scene: SceneRecord,
    playing: World,
}

impl Game {
    /// Starts the game `seed`: up to two imprints in its level, some of their members edited.
    fn start(seed: u64) -> Self {
        let mut rng = Lcg(seed);
        let turret = turret();
        let stamp = AssetUUID::new();
        let library = Library::default().with(stamp, turret.record.clone());
        let mut authored = edited_world(&mut rng);
        for _ in 0..rng.below(3) {
            lay_stamp(&mut authored, stamp, &library).expect("instantiates");
        }
        for step in 30..30 + rng.below(15) {
            edit(&mut authored, &mut rng, step);
        }
        let made: Vec<EntityId> = authored
            .iter_entities()
            .filter(|entity| id(&authored, *entity).is_created())
            .collect();
        for entity in made {
            authored.mark_authored(entity).expect("authored");
        }
        let scene = save(&authored, &library);
        let playing = Self::opened(&scene, &library);
        assert_came_back(&authored, &playing, &format!("the level of {seed}"));
        Self {
            level: expand(&scene, &library).expect("expands"),
            rng,
            turret,
            stamp,
            library,
            scene,
            playing,
        }
    }

    /// `scene` opened in a world that knows every component the edits use.
    fn opened(scene: &SceneRecord, library: &Library) -> World {
        let mut world = open(scene, library);
        if world.components().key_named(PATROL).is_none() {
            declare_patrol(&mut world);
        }
        world
    }

    /// Plays `turns` random edits, one in eight of them the making of an imprint.
    fn play(&mut self, turns: usize) {
        for step in 0..turns {
            if self.rng.below(8) == 0 {
                self.make_an_imprint();
            } else {
                edit(&mut self.playing, &mut self.rng, 100 + step);
            }
        }
    }

    fn make_an_imprint(&mut self) {
        let root = self.playing.reserver().reserve();
        lay_stamp_at(&mut self.playing, root, self.stamp, &self.library).expect("instantiates");
    }

    fn saved(&self) -> SaveRecord {
        capture_save(&self.playing, self.stamp, &self.level, &self.library)
            .unwrap_or_else(|e| panic!("the game does not save: {e}"))
    }
}

/// `save` written to a file in one encoding or another, and read back.
fn through_a_file(save: &SaveRecord, rng: &mut Lcg) -> SaveRecord {
    let (name, encoding) = every_encoding()[rng.below(3)];
    let file = write_save_file(save, encoding).unwrap_or_else(|e| panic!("{name}: {e}"));
    read_save_file(&file).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// The game of `save` over `level`, and what laying one over the other reports.
fn loaded(level: &SceneRecord, save: &SaveRecord, library: &Library) -> (World, Vec<ReportEntry>) {
    let (record, report) = compose_reporting(level, save, library)
        .unwrap_or_else(|e| panic!("the game does not compose: {e}"));
    let mut world = World::new();
    prepare_game(&mut world, &record)
        .unwrap_or_else(|e| panic!("the game does not load: {e}"))
        .commit(&mut world, Identity::Keep);
    (world, report)
}

/// The entries of `report` that say the save and the level disagreed.
fn disagreements(report: &[ReportEntry]) -> Vec<&ReportEntry> {
    report
        .iter()
        .filter(|entry| {
            matches!(
                entry.kind,
                ReportKind::BothChanged | ReportKind::RemovedFromScene | ReportKind::MergeRefused
            )
        })
        .collect()
}

/// Over the level it was taken from, a save gives back the world that was played.
#[test]
fn a_game_saved_and_loaded_is_the_one_that_was_played() {
    for seed in 0..GAMES {
        let mut game = Game::start(seed);
        let turns = game.rng.below(40);
        game.play(turns);

        let save = through_a_file(&game.saved(), &mut game.rng);
        let (back, report) = loaded(&game.level, &save, &game.library);

        let context = format!("game {seed}, {turns} turns");
        assert_came_back(&game.playing, &back, &context);
        assert_same_rows(&game.playing, &back, &[PATROL, TURRET], &context);
        assert_eq!(
            disagreements(&report),
            Vec::<&ReportEntry>::new(),
            "{context}"
        );
    }
}

/// A game nobody played holds no difference, though its level holds imprints.
#[test]
fn a_game_left_alone_is_saved_as_no_difference() {
    for seed in 0..GAMES {
        let game = Game::start(seed);
        let save = game.saved();
        assert!(save.sheet.is_empty(), "game {seed}: {:?}", save.sheet);
        assert!(save.imprints.is_empty(), "game {seed}: {:?}", save.imprints);
    }
}

/// Loading a save, playing on and saving again loses nothing of either session.
#[test]
fn a_game_played_on_after_a_load_is_saved_as_well() {
    for seed in 0..GAMES {
        let mut game = Game::start(seed);
        for session in 0..3 {
            let turns = game.rng.below(15);
            game.play(turns);
            let save = through_a_file(&game.saved(), &mut game.rng);
            let (mut back, _) = loaded(&game.level, &save, &game.library);
            assert_came_back(&game.playing, &back, &format!("game {seed}, {session}"));
            if back.components().key_named(PATROL).is_none() {
                declare_patrol(&mut back);
            }
            game.playing = back;
        }
    }
}

/// What play and a patch each changed apart is all there, and nothing is
/// reported: names from the game, places from the level, lights from the stamp.
#[test]
fn a_patch_reaches_every_value_the_game_left_alone() {
    for seed in 0..GAMES {
        let mut game = Game::start(seed);
        let entities: Vec<EntityId> = game.playing.iter_entities().collect();
        for (n, entity) in entities.into_iter().enumerate() {
            if game.rng.below(2) == 0 {
                if let Some(mut name) = game.playing.get_mut::<Name>(entity) {
                    name.0 = format!("met {n}");
                }
            }
        }
        game.make_an_imprint();
        let save = through_a_file(&game.saved(), &mut game.rng);

        let (corrected, ()) = edited(&game.turret.record, |stamp| {
            let root = entity(stamp, game.turret.root);
            stamp.get_mut::<Light>(root).expect("lit").enabled = false;
        });
        let library = Library::default().with(game.stamp, corrected);
        let mut patched = Game::opened(&game.scene, &library);
        let entities: Vec<EntityId> = patched.iter_entities().collect();
        for (n, entity) in entities.into_iter().enumerate() {
            if game.rng.below(2) == 0 {
                if let Some(mut place) = patched.get_mut::<Transform>(entity) {
                    place.translation = Vec3::new(1000.0 + n as f32, 0.0, 0.0);
                }
            }
        }
        let level = capture_world(&patched).expect("captures");

        let (back, report) = loaded(&level, &save, &library);

        assert_eq!(
            disagreements(&report),
            Vec::<&ReportEntry>::new(),
            "game {seed}"
        );
        assert_eq!(
            back.iter_entities().count(),
            patched.iter_entities().count() + 3,
            "game {seed}: the level's entities and the turret the game made"
        );
        let there = entity_map(&patched, &back);
        for (&authored, &twin) in &there {
            let mut expected: BTreeMap<&str, serde_json::Value> = components_of(&patched, authored)
                .into_iter()
                .map(|(name, json)| (name, remap(&json, &there)))
                .collect();
            let played = entity(&game.playing, id(&patched, authored));
            if let Some(name) = components_of(&game.playing, played).remove("Name") {
                expected.insert("Name", name);
            }
            assert_eq!(components_of(&back, twin), expected, "game {seed}");
        }
    }
}
