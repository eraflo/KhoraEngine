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

use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::rig::{boot, resource, until_some, world, App, Scratch};
use khora_sdk::prelude::ecs::{Name, ZoneId};
use khora_sdk::prelude::AssetUUID;
use khora_sdk::{
    AssetService, EngineCore, GameWorld, IndexHub, IndexKind, Runtime, SerializationGoal,
    SerializationService, ZoneStage,
};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// Writes the level at `path` of `project`: a lone tree.
fn write_level(project: &Scratch, path: &str) {
    let mut world = GameWorld::new();
    world.spawn(Name::new("Tree"));
    let level = SerializationService::new()
        .save_world(world.inner_world(), SerializationGoal::EditorInterchange)
        .expect("the level saves");
    project.write(path, level.to_bytes());
}

/// Indexes the project at `root` off the frame, as `kind`, and waits for it.
#[track_caller]
fn index(engine: &mut EngineCore<App>, root: &Path, kind: IndexKind) {
    let hub = resource::<Arc<IndexHub>>(engine.runtime());
    let ticket = hub.file(root, kind);
    let indexed = until_some(engine, "the index to land", |_| hub.take_outcome(ticket));
    indexed.expect("the project is indexed");
}

/// Opens the level at `path`, and returns why it did not open.
#[track_caller]
fn open(engine: &mut EngineCore<App>, path: &str) -> Result<(), String> {
    let level = AssetUUID::new_v5(path);
    let ticket = world(engine).open_zone(level).expect("it is not open");
    let outcome = until_some(engine, "the level to land", |engine| {
        world(engine).take_load_outcome(ticket)
    });
    outcome.map_err(|error| error.to_string())?;
    let zone = ZoneId::of_level(level);
    let mut states = world(engine).zones().into_iter();
    let is_open = states.any(|state| state.zone == zone && state.stage == ZoneStage::Open);
    is_open
        .then_some(())
        .ok_or_else(|| "it is not open".to_owned())
}

/// **The levels are those of the project open**: one opened, or indexed anew, once the engine
/// runs opens its levels.
#[test]
fn a_project_indexed_once_the_engine_runs_opens_its_levels() {
    let project = Scratch::new("zones-opened-later");
    write_level(&project, WOOD);
    let mut runtime = Runtime::new();
    let assets = Arc::new(Mutex::new(AssetService::empty()));
    runtime.services.insert(assets);
    let mut engine = boot(App::idle(), runtime);

    index(&mut engine, project.root(), IndexKind::Open);

    assert_eq!(open(&mut engine, WOOD), Ok(()));
    write_level(&project, TOWN);
    index(&mut engine, project.root(), IndexKind::Reindex);
    assert_eq!(open(&mut engine, TOWN), Ok(()));
}
