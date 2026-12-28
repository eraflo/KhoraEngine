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

//! A checkpoint asked behind a return not done yet, and the scene loads filed after it:
//! they end as they would with no return before them.

use khora_core::scene::SerializationGoal;
use khora_data::ecs::World;
use khora_data::scene::loading::{LoadKind, SceneSource};
use khora_io::serialization::SerializationService;

use super::checkpoints::{engine_with_old, names, spawn};
use super::stamped_project::bytes;

/// Returns the scene of one authored entity called `name`.
fn scene_of(name: &str) -> SceneSource {
    let mut world = World::new();
    spawn(&mut world, name);
    let file = SerializationService::new()
        .save_world(&world, SerializationGoal::EditorInterchange)
        .expect("the scene saves");
    bytes(&file)
}

/// **A load filed after a checkpoint is undone by the return to it**, whether the
/// checkpoint was laid at the call or waited behind a return.
#[test]
fn a_load_filed_after_a_checkpoint_does_not_land_again_over_it() {
    for behind_a_return in [false, true] {
        let (mut engine, checkpoints) = engine_with_old();
        checkpoints.lay(&mut engine.world).expect("room");
        if behind_a_return {
            assert!(checkpoints.go_back(&mut engine.world));
        }
        checkpoints.lay(&mut engine.world).expect("room");
        let ticket = engine.file(LoadKind::Add(scene_of("Hero")));
        engine.settle();
        assert_eq!(names(&engine.world), ["Hero", "Old"], "the premise");

        assert!(checkpoints.go_back(&mut engine.world));
        engine.on_the_frame();
        assert!(!engine.hub().is_pending(ticket), "{behind_a_return}");
        engine.settle();

        assert_eq!(names(&engine.world), ["Old"], "{behind_a_return}");
    }
}
