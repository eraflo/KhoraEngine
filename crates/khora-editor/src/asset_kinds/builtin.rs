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

//! What the editor does with the engine's own asset kinds.

use std::sync::{Arc, Mutex};

use khora_sdk::khora_core::asset::{kinds, AssetUUID, InlineMaterial, Material};
use khora_sdk::khora_data::ecs::AssetRef;
use khora_sdk::prelude::ecs::EntityId;
use khora_sdk::prelude::materials::StandardMaterial;
use khora_sdk::GameWorld;

use super::{AssetKindEditor, Assign, Open, Place, Placement};
use crate::project_vfs::ProjectVfs;

inventory::submit! {
    AssetKindEditor {
        kind: kinds::MESH,
        open: Open::External,
        place: Some(Place::Custom(place_mesh)),
        assign: None,
    }
}

inventory::submit! {
    AssetKindEditor {
        kind: kinds::PREFAB,
        open: Open::Instantiate,
        place: Some(Place::Instantiate),
        assign: None,
    }
}

inventory::submit! {
    AssetKindEditor {
        kind: kinds::SCENE,
        open: Open::LoadScene,
        place: Some(Place::OpenScene),
        assign: None,
    }
}

inventory::submit! {
    AssetKindEditor {
        kind: kinds::MATERIAL,
        open: Open::External,
        place: None,
        assign: Some(Assign::Attach),
    }
}

inventory::submit! {
    AssetKindEditor {
        kind: kinds::TEXTURE,
        open: Open::External,
        place: None,
        assign: Some(Assign::Custom(assign_texture)),
    }
}

inventory::submit! {
    AssetKindEditor {
        kind: kinds::SCRIPT,
        open: Open::Script,
        place: None,
        assign: None,
    }
}

inventory::submit! {
    AssetKindEditor {
        kind: kinds::SOUND,
        open: Open::External,
        place: None,
        assign: None,
    }
}

inventory::submit! {
    AssetKindEditor {
        kind: kinds::SHADER,
        open: Open::External,
        place: None,
        assign: None,
    }
}

inventory::submit! {
    AssetKindEditor {
        kind: kinds::FONT,
        open: Open::External,
        place: None,
        assign: None,
    }
}

/// Places a mesh: a glTF's default scene when indexed, else one meshed entity, returned.
///
/// The scene is instantiated node by node with its materials. Any other mesh
/// (an OBJ, a glTF primitive part, a glTF whose scene is not indexed) spawns as
/// one entity with a default material.
fn place_mesh(
    project_vfs: Option<&Arc<Mutex<ProjectVfs>>>,
    world: &mut GameWorld,
    placement: Placement,
) -> Option<EntityId> {
    let scene = AssetUUID::sub_asset(placement.asset, "scene");
    // The lock is let go before instantiating, which reads the project again.
    let scene_indexed = project_vfs
        .and_then(|pvfs| pvfs.lock().ok())
        .is_some_and(|pvfs| pvfs.assets().index().get_metadata(&scene).is_some());
    if scene_indexed {
        crate::commands::spawn_prefab(project_vfs, world, scene, placement.parent);
        return None;
    }
    let name = crate::commands::indexed_asset(project_vfs, placement.asset)
        .map_or_else(|| "Mesh".to_owned(), |asset| asset.display_name);
    let entity = crate::ops::spawn_mesh_asset(world, placement.asset, placement.point, &name);
    if let Some(parent) = placement.parent {
        world.set_parent(entity, Some(parent));
    }
    Some(entity)
}

/// Gives `entity` a fresh inline standard material whose base colour is the texture `texture`.
fn assign_texture(world: &mut GameWorld, entity: EntityId, texture: AssetUUID) {
    let material = StandardMaterial {
        base_color_texture: Some(texture),
        ..Default::default()
    };
    world.add_component(
        entity,
        AssetRef::<Box<dyn Material>>::Local(InlineMaterial::new(Box::new(material))),
    );
}
