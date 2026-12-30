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

//! What a game keeps outside its world: provided by the app or the engine, saved, loaded and
//! started over through its `GameWorld`.

use std::sync::{Arc, Mutex, RwLock};

use khora_sdk::khora_data::scene::SaveFile;
use khora_sdk::prelude::AssetUUID;
use khora_sdk::{
    register_save_section, EngineApp, EngineCore, GameWorld, InputEvent, PhaseProvider, Runtime,
    SaveSection, SceneFile, SerializationGoal, SerializationService, WindowConfig,
};
use serde::{Deserialize, Serialize};

const GOAL: SerializationGoal = SerializationGoal::EditorInterchange;

/// The name of a section no build registers.
const UNKNOWN: &str = "tests/sdk/of_a_mod";

/// How the player stands with the town.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Renown {
    points: u32,
}
register_save_section!(Renown, "tests/sdk/renown");

/// The last words heard.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Rumours {
    heard: Vec<String>,
}
register_save_section!(Rumours, "tests/sdk/rumours");

/// A game that provides its renown, and leaves its rumours to the engine.
#[derive(Default)]
struct Game {
    renown: Arc<RwLock<Renown>>,
    /// The sections in the runtime as the game was set up.
    at_setup: Arc<Mutex<Option<(Renown, Rumours)>>>,
}

impl PhaseProvider for Game {}
impl EngineApp for Game {
    fn window_config() -> WindowConfig {
        WindowConfig::default()
    }
    fn new() -> Self {
        Self::default()
    }
    fn provide(&self, runtime: &mut Runtime) {
        runtime.resources.insert(Arc::clone(&self.renown));
    }
    fn setup(&mut self, _world: &mut GameWorld, runtime: &Runtime) {
        let resources = &runtime.resources;
        let renown = resources.get::<Arc<RwLock<Renown>>>();
        let rumours = resources.get::<Arc<RwLock<Rumours>>>();
        if let (Some(renown), Some(rumours)) = (renown, rumours) {
            let renown = renown.read().expect("sound").clone();
            let rumours = rumours.read().expect("sound").clone();
            *self.at_setup.lock().expect("sound") = Some((renown, rumours));
        }
    }
    fn update(&mut self, _world: &mut GameWorld, _inputs: &[InputEvent]) {}
}

fn renown_of(points: u32) -> Arc<RwLock<Renown>> {
    Arc::new(RwLock::new(Renown { points }))
}

/// Returns an engine running a game whose renown is `renown`.
fn running(renown: &Arc<RwLock<Renown>>) -> EngineCore<Game> {
    let game = Game {
        renown: Arc::clone(renown),
        ..Game::default()
    };
    let mut engine = EngineCore::<Game>::new();
    engine.bootstrap(game, Runtime::new());
    engine
}

/// Returns the game `engine` runs.
fn world(engine: &mut EngineCore<Game>) -> &mut GameWorld {
    engine.game_world_mut().expect("the engine runs")
}

/// Returns the rumours the engine keeps for the game.
#[track_caller]
fn rumours_of(engine: &EngineCore<Game>) -> Arc<RwLock<Rumours>> {
    let rumours = engine.runtime().resources.get::<Arc<RwLock<Rumours>>>();
    rumours.expect("the engine provides it").clone()
}

/// Returns the level the games are in: nothing in it.
fn level() -> (AssetUUID, SceneFile) {
    let service = SerializationService::new();
    let level = service.save_world(GameWorld::new().inner_world(), GOAL);
    let id = AssetUUID::new_v5("levels/empty.kscene");
    (id, level.expect("an empty level saves"))
}

#[track_caller]
fn saved(world: &mut GameWorld) -> SceneFile {
    let (id, level) = level();
    world.save_game(id, &level, GOAL).expect("the game saves")
}

#[track_caller]
fn load(world: &mut GameWorld, save: &SceneFile) {
    let (id, level) = level();
    let read = world.load_game(save, id, &level).expect("the game loads");
    assert!(read.is_clean(), "{read:?}");
}

/// Returns `save` with a section no build registers.
#[track_caller]
fn with_a_mod(save: &SceneFile) -> SceneFile {
    let mut save = SaveFile::read(save).expect("it reads");
    save.sections.insert(UNKNOWN.to_owned(), vec![0xC1, 7]);
    save.to_file()
}

/// Returns whether `save` holds the section no build registers.
#[track_caller]
fn holds_a_mod(save: &SceneFile) -> bool {
    let save = SaveFile::read(save).expect("it reads");
    save.sections.contains_key(UNKNOWN)
}

/// **Every section is in the runtime at its default as a game is set up**; once the engine has
/// booted, the one the app provides is there in place of the engine's.
#[test]
fn the_sections_are_there_as_the_game_is_set_up() {
    let renown = renown_of(5);
    let game = Game {
        renown: Arc::clone(&renown),
        ..Game::default()
    };
    let at_setup = Arc::clone(&game.at_setup);
    let mut engine = EngineCore::<Game>::new();

    engine.bootstrap(game, Runtime::new());

    let seen = at_setup.lock().expect("sound").take();
    assert_eq!(seen, Some((Renown::default(), Rumours::default())));
    let booted = engine.runtime().resources.get::<Arc<RwLock<Renown>>>();
    assert!(Arc::ptr_eq(booted.expect("it is there"), &renown));
    assert_eq!(renown.read().expect("sound").points, 5, "as provided");
    let rumours = rumours_of(&engine);
    assert_eq!(*rumours.read().expect("sound"), Rumours::default());
}

/// **The section an app provides is the one saved**, and the one a load fills.
#[test]
fn a_section_the_app_provides_is_the_one_saved() {
    let renown = renown_of(5);
    let mut engine = running(&renown);
    let heard = vec!["the well is dry".to_owned()];
    rumours_of(&engine).write().expect("sound").heard = heard.clone();

    let save = saved(world(&mut engine));

    let sections = SaveFile::read(&save).expect("it reads").sections;
    assert!([Renown::NAME, Rumours::NAME].map(|name| sections.contains_key(name)) == [true; 2]);
    let other = renown_of(1);
    let mut again = running(&other);
    load(world(&mut again), &save);
    assert_eq!(other.read().expect("sound").points, 5);
    assert_eq!(rumours_of(&again).read().expect("sound").heard, heard);
}

/// **A new game starts its sections over**, and forgets what a save held of a section no build
/// registers.
#[test]
fn a_new_game_starts_its_sections_over() {
    let renown = renown_of(5);
    let mut engine = running(&renown);
    let save = with_a_mod(&saved(world(&mut engine)));
    load(world(&mut engine), &save);
    rumours_of(&engine).write().expect("sound").heard = vec!["a rumour".to_owned()];
    assert!(holds_a_mod(&saved(world(&mut engine))), "it was kept");

    world(&mut engine).reset_sections();

    assert_eq!(*renown.read().expect("sound"), Renown::default());
    let rumours = rumours_of(&engine);
    assert_eq!(*rumours.read().expect("sound"), Rumours::default());
    assert!(!holds_a_mod(&saved(world(&mut engine))));
}

/// **A world no engine runs keeps the sections of its save as they are**, until they start over.
#[test]
fn a_world_no_engine_runs_keeps_the_sections_of_its_save() {
    let mut engine = running(&renown_of(5));
    let save = with_a_mod(&saved(world(&mut engine)));
    let mut alone = GameWorld::new();
    load(&mut alone, &save);

    let kept = SaveFile::read(&saved(&mut alone))
        .expect("it reads")
        .sections;
    assert_eq!(kept, SaveFile::read(&save).expect("it reads").sections);
    assert!(kept.contains_key(Renown::NAME));
    alone.reset_sections();
    let kept = SaveFile::read(&saved(&mut alone))
        .expect("it reads")
        .sections;
    assert!(kept.is_empty(), "{kept:?}");
}
