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

//! The levels of a project, read as its assets are.

use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_core::scene::SerializationGoal;
use khora_data::ecs::World;
use khora_io::asset::{AssetIdRegistry, AssetService};
use khora_io::levels::{AssetLevels, LevelSource};
use khora_io::serialization::SerializationService;
use khora_io::trust::{FileGuard, Refusals, Trust};
use khora_telemetry::MetricsRegistry;

use super::rig::put;

/// **A level is read by its asset**, byte for byte; one the project does not hold says so.
#[test]
fn a_projects_level_is_read_by_its_asset() {
    let project = tempfile::tempdir().expect("a temporary project");
    let mut world = World::new();
    put(&mut world, 1, "Tree", 1.0);
    let scene = SerializationService::new()
        .save_world(&world, SerializationGoal::EditorInterchange)
        .expect("the level saves")
        .to_bytes();
    let path = project.path().join("assets/scenes/wood.kscene");
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
    std::fs::write(path, &scene).expect("the level is written");
    let guard = FileGuard::new(project.path(), Trust::Project, Refusals::detached());
    let assets = AssetService::open_loose_files(
        project.path(),
        &AssetIdRegistry::load_or_unread(&guard),
        Arc::new(MetricsRegistry::new()),
    )
    .expect("the project opens");
    let levels = AssetLevels::new(Arc::new(Mutex::new(assets)));

    let read = levels.level(AssetUUID::new_v5("scenes/wood.kscene"));
    assert_eq!(read, Ok(scene));

    let missing = AssetUUID::new_v5("scenes/lost.kscene");
    let refused = levels.level(missing).expect_err("there is none");
    assert!(refused.contains(&missing.to_string()), "{refused}");
}
