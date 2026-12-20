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

//! What the editor does with an asset of each kind, built-in or a game's:
//! the verbs each kind declares, and what they make once carried out.

mod built_ins;
mod game_kind;
mod menu;

use std::sync::{Arc, Mutex};

use khora_sdk::editor_ui::EditorRequest;
use khora_sdk::khora_core::asset::{AssetKind, AssetUUID};
use khora_sdk::prelude::ecs::{EntityId, Name, Transform};
use khora_sdk::{EditorState, GameWorld};

use crate::tests::gltf_fixture::GltfProject;

/// The kind the index of `project` lists the asset `uuid` under.
fn indexed_kind(project: &GltfProject, uuid: AssetUUID) -> Option<AssetKind> {
    let pvfs = project.vfs.lock().expect("the project");
    let kind = pvfs.assets().index().get_metadata(&uuid).map(|m| m.kind);
    kind
}

/// An entity standing in the scene, a drop target.
fn target(world: &mut GameWorld) -> EntityId {
    world.spawn((Transform::identity(), Name::new("Target")))
}

/// An editor state with `requests` queued.
fn queued(requests: Vec<EditorRequest>) -> Arc<Mutex<EditorState>> {
    let state = Arc::new(Mutex::new(EditorState::default()));
    {
        let mut guard = state.lock().expect("the editor state");
        for request in requests {
            guard.push_request(request);
        }
    }
    state
}
