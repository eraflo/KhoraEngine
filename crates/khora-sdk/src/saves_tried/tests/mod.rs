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

//! An old save tried by a packed game: each test plays a former version of a game, saves it, and
//! has today's version, packed, say what becomes of that save.

mod answer;
mod beside_a_running_game;
mod refused;
mod saves;
mod spoken;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_data::scene::record::ReportKind;
use khora_data::scene::Directives;
use khora_io::script::declarations::{apply_declarations, DeclaredComponents};
use khora_io::script::project_compiler::ProjectCompiler;

use super::{try_save, TriedSave};
use crate::prelude::ecs::{Name, Transform};
use crate::prelude::math::Vec3;
use crate::run_default::tests::{profiles_scratch, GameDir};
use crate::{
    EngineApp, GameWorld, InputEvent, LevelSource, PhaseProvider, Runtime, SceneFile,
    SerializationGoal, SerializationService, WindowConfig, ZoneStage,
};

const HOUSE: &str = "levels/house.kscene";
const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

const GOAL: SerializationGoal = SerializationGoal::EditorInterchange;

fn level(path: &str) -> AssetUUID {
    AssetUUID::new_v5(path)
}

fn stand(world: &mut GameWorld, name: &str, x: f32) -> EntityId {
    let place = Transform::from_translation(Vec3::new(x, 0.0, 0.0));
    world.spawn((place, Name::new(name)))
}

/// Moves what `world` calls `name`, in any zone, to `to`.
#[track_caller]
fn carry(world: &mut GameWorld, name: &str, to: f32) {
    let is_it = |one: &EntityId| {
        let known = world.get_component::<Name>(*one);
        known.is_some_and(|known| known.as_str() == name)
    };
    let found: Vec<EntityId> = world.iter_entities().filter(is_it).collect();
    let [one] = found[..] else {
        panic!("{} entities are called `{name}`, not one", found.len());
    };
    world.update_transform(one, |place| place.translation.x = to);
}

/// Opens the level at `path` as its zone, at the call.
#[track_caller]
fn open(world: &mut GameWorld, path: &str) {
    let ticket = world.open_zone(level(path)).expect("it is not open");
    let outcome = world.take_load_outcome(ticket).expect("done at the call");
    outcome.expect("the level reads");
}

/// One version of a game: its levels by path, its script and its `saves.ron`.
#[derive(Clone, Default)]
struct Version {
    levels: Vec<(&'static str, Vec<u8>)>,
    script: Option<&'static str>,
    saves_ron: Option<&'static str>,
}

impl LevelSource for Version {
    fn level(&self, id: AssetUUID) -> Result<Vec<u8>, String> {
        let mut levels = self.levels.iter();
        let found = levels.find(|(path, _)| level(path) == id);
        let found = found.map(|(_, file)| file.clone());
        found.ok_or_else(|| format!("nobody wrote the level {id}"))
    }

    fn level_named(&self, name: &str) -> Option<AssetUUID> {
        let mut levels = self.levels.iter();
        levels.any(|(path, _)| *path == name).then(|| level(name))
    }

    fn directives(&self) -> Result<Directives, String> {
        Directives::parse(self.saves_ron.unwrap_or("[]"))
    }
}

impl Version {
    /// Returns this version with the level at `path` too, holding `things`: the id, name and place of each.
    fn with_level(mut self, path: &'static str, things: &[(u64, &str, f32)]) -> Self {
        let mut world = GameWorld::new();
        for (id, name, x) in things {
            let one = stand(&mut world, name, *x);
            let inner = world.inner_world_mut();
            inner.set_persistent_id(one, PersistentId::authored(*id));
        }
        let file = SerializationService::new().save_world(world.inner_world(), GOAL);
        let file = file.expect("the level saves").to_bytes();
        self.levels.push((path, file));
        self
    }

    /// Returns a world no engine runs, with these levels and what the script declares.
    fn world(&self) -> GameWorld {
        let mut world = GameWorld::new();
        world.set_levels(Arc::new(self.clone()));
        if let Some(script) = self.script {
            let scratch = GameDir::new("old-saves-script");
            scratch.asset("scripts/things.erg", script.as_bytes());
            let compiled = ProjectCompiler::default().compile_all(&scratch.path().join("assets"));
            let report = apply_declarations(
                world.inner_world_mut(),
                &mut DeclaredComponents::default(),
                &compiled.declarations,
            );
            assert!(!report.registered.is_empty(), "{report:?}");
        }
        world
    }

    fn house(&self) -> SceneFile {
        let file = self.level(level(HOUSE)).expect("this version has a house");
        SceneFile::from_bytes(&file).expect("the level parses")
    }

    /// Returns a game that starts in its house.
    fn at_home(&self) -> GameWorld {
        let mut world = self.world();
        let opened =
            SerializationService::new().replace_world(&self.house(), world.inner_world_mut());
        opened.expect("the house opens");
        world
    }

    /// Returns the save of `game`, in its house.
    #[track_caller]
    fn save(&self, game: &mut GameWorld) -> SceneFile {
        let saved = game.save_game(level(HOUSE), &self.house(), GOAL);
        saved.expect("the game saves")
    }

    /// Returns what loading `save` in this version says, the zones it left opened after.
    ///
    /// It is what a test checks its own setup with, whatever a trial says.
    #[track_caller]
    fn said(&self, save: &SceneFile) -> Vec<ReportKind> {
        let mut world = self.world();
        let read = world.load_game(save, level(HOUSE), &self.house());
        let mut entries = read.expect("the game loads").entries;
        for left in world.zones() {
            if matches!(left.stage, ZoneStage::Closed { .. }) {
                let ticket = world.open_zone_as(left.zone, left.level);
                let outcome = world.take_load_outcome(ticket.expect("it is left"));
                let outcome = outcome.expect("done at the call");
                entries.extend(outcome.expect("the zone opens").entries);
            }
        }
        entries.into_iter().map(|entry| entry.kind).collect()
    }
}

/// A game that gives nothing, and must be neither set up nor played by a trial.
struct Game;

impl PhaseProvider for Game {}
impl EngineApp for Game {
    fn window_config() -> WindowConfig {
        WindowConfig::default()
    }
    fn new() -> Self {
        Game
    }
    fn setup(&mut self, _world: &mut GameWorld, _runtime: &Runtime) {
        panic!("a trial sets no game up");
    }
    fn update(&mut self, _world: &mut GameWorld, _inputs: &[InputEvent]) {
        panic!("a trial plays no frame");
    }
}

/// Today's version of a game, packed beside its binary, and the folder of its old saves.
struct Today {
    game: GameDir,
    exe_dir: PathBuf,
}

impl Today {
    /// Packs `version`, for the test `tag`.
    fn pack(tag: &str, version: &Version) -> Self {
        let game = GameDir::new(tag);
        std::fs::create_dir_all(game.path().join("project")).expect("the project's folder");
        if let Some(text) = version.saves_ron {
            let at = game.path().join("project").join("saves.ron");
            std::fs::write(at, text).expect("the file is written");
        }
        let levels = version.levels.iter();
        let mut files: Vec<_> = levels
            .map(|(path, file)| (*path, file.as_slice()))
            .collect();
        if let Some(script) = version.script {
            files.push(("scripts/things.erg", script.as_bytes()));
        }
        let exe_dir = game.packed(&files);
        let today = Self { game, exe_dir };
        std::fs::create_dir_all(today.folder()).expect("the folder of saves");
        today
    }

    /// Returns the folder of its old saves.
    fn folder(&self) -> PathBuf {
        self.game.path().join("old")
    }

    /// Puts `save` among its old saves, as `name`, and returns where it is.
    fn keep(&self, name: &str, save: &SceneFile) -> PathBuf {
        let path = self.folder().join(name);
        crate::write_save(&path, save).expect("the save is written");
        path
    }

    /// Returns what the game `A` answers once it tried the old save at `path`.
    #[track_caller]
    fn answer<A: EngineApp>(&self, path: &Path) -> TriedSave {
        // Never the profiles of whoever runs the tests.
        std::env::set_var(khora_io::profiles::PROFILES_VAR, profiles_scratch());
        let mut out = Vec::new();
        let key = Some(self.game.pack_key());
        let tried = try_save::<A>(&self.exe_dir, key, path, &mut out);
        tried.expect("the trial goes to its end");
        one_answer(&out)
    }

    /// Returns what the game says of `save`.
    #[track_caller]
    fn says_of(&self, save: &SceneFile) -> TriedSave {
        self.answer::<Game>(&self.keep("slot.ksave", save))
    }
}

/// Returns the one answer there is in what a game printed.
#[track_caller]
fn one_answer(printed: &[u8]) -> TriedSave {
    let text = String::from_utf8(printed.to_vec()).expect("the answer is text");
    let mut answers = text.lines().filter_map(TriedSave::read);
    let answer = answers.next();
    let answer = answer.unwrap_or_else(|| panic!("the game answered nothing: {text}"));
    assert_eq!(answers.next(), None, "one save, one answer: {text}");
    answer
}

/// Fails unless `tried` loads and has nothing to say.
#[track_caller]
fn assert_says_nothing(tried: &TriedSave) {
    let name = tried.name.clone();
    let nothing = TriedSave {
        name,
        ..TriedSave::default()
    };
    assert_eq!(tried, &nothing);
}
