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

//! Levels opened from a project whose assets are indexed once the engine runs, as a game over
//! loose files and the editor do.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use khora_sdk::prelude::ecs::{Name, ZoneId};
use khora_sdk::prelude::AssetUUID;
use khora_sdk::{
    AssetService, EngineApp, EngineCore, GameWorld, IndexHub, IndexKind, InputEvent, PhaseProvider,
    Runtime, SerializationGoal, SerializationService, WindowConfig, ZoneStage,
};

/// The most frames something filed may take to land, about 10 ms apart: a bound.
const MAX_FRAMES: usize = 500;

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// A game that does nothing by itself.
struct Game;

impl PhaseProvider for Game {}
impl EngineApp for Game {
    fn window_config() -> WindowConfig {
        WindowConfig::default()
    }
    fn new() -> Self {
        Game
    }
    fn setup(&mut self, _world: &mut GameWorld, _runtime: &Runtime) {}
    fn update(&mut self, _world: &mut GameWorld, _inputs: &[InputEvent]) {}
}

/// The folder of a project, removed when dropped.
struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let name = format!("khora-sdk-zones-opened-later-{}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Writes the level at `path` of the project at `root`: a lone tree.
fn write_level(root: &Path, path: &str) {
    let mut world = GameWorld::new();
    world.spawn(Name::new("Tree"));
    let level = SerializationService::new()
        .save_world(world.inner_world(), SerializationGoal::EditorInterchange)
        .expect("the level saves");
    let file = root.join("assets").join(path);
    std::fs::create_dir_all(file.parent().expect("a folder")).expect("the folder");
    std::fs::write(file, level.to_bytes()).expect("the level is written");
}

/// Plays frames until `done` returns something.
#[track_caller]
fn frames_until<T>(
    engine: &mut EngineCore<Game>,
    mut done: impl FnMut(&mut EngineCore<Game>) -> Option<T>,
) -> T {
    for _ in 0..MAX_FRAMES {
        engine.tick();
        if let Some(found) = done(engine) {
            return found;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("nothing landed within {MAX_FRAMES} frames");
}

/// Indexes the project at `root` off the frame, as `kind`, and waits for it.
#[track_caller]
fn index(engine: &mut EngineCore<Game>, root: &Path, kind: IndexKind) {
    let hub = engine.runtime().resources.get::<Arc<IndexHub>>();
    let hub = Arc::clone(hub.expect("the boot installs it"));
    let ticket = hub.file(root, kind);
    frames_until(engine, |_| hub.take_outcome(ticket)).expect("the project is indexed");
}

/// Opens the level at `path`, and returns why it did not open.
#[track_caller]
fn open(engine: &mut EngineCore<Game>, path: &str) -> Result<(), String> {
    let level = AssetUUID::new_v5(path);
    let world = engine.game_world_mut().expect("a booted engine");
    let ticket = world.open_zone(level).expect("it is not open");
    let outcome = frames_until(engine, |engine| {
        engine.game_world_mut()?.take_load_outcome(ticket)
    });
    outcome.map_err(|error| error.to_string())?;
    let world = engine.game_world_mut().expect("a booted engine");
    let zone = ZoneId::of_level(level);
    let mut states = world.zones().into_iter();
    let is_open = states.any(|state| state.zone == zone && state.stage == ZoneStage::Open);
    is_open
        .then_some(())
        .ok_or_else(|| "it is not open".to_owned())
}

/// **The levels are those of the project open**: one opened, or indexed anew, once the engine
/// runs opens its levels.
#[test]
fn a_project_indexed_once_the_engine_runs_opens_its_levels() {
    let project = Project::new();
    let root = project.0.as_path();
    write_level(root, WOOD);
    let mut runtime = Runtime::new();
    let assets = Arc::new(Mutex::new(AssetService::empty()));
    runtime.services.insert(assets);
    let mut engine = EngineCore::<Game>::new();
    engine.bootstrap(Game, runtime);

    index(&mut engine, root, IndexKind::Open);

    assert_eq!(open(&mut engine, WOOD), Ok(()));
    write_level(root, TOWN);
    index(&mut engine, root, IndexKind::Reindex);
    assert_eq!(open(&mut engine, TOWN), Ok(()));
}
