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

//! [`SharedNamedIndex`], the one named index of an asset store, read by every reader of what is named.

use std::sync::{Arc, Mutex};

use khora_core::sync::LockExt;
use khora_core::Runtime;

use super::NamedIndex;
use crate::assets::{AssetStore, NamedSet};
use crate::ecs::World;

/// The named index an asset store keeps as a ledger (`store.ledger::<SharedNamedIndex>()`).
///
/// Every read refreshes it first, so what it answers is exact whatever ran before.
#[derive(Debug, Default)]
pub struct SharedNamedIndex {
    /// The index, refreshed by each read.
    pub(crate) index: Mutex<NamedIndex>,
}

impl SharedNamedIndex {
    /// Returns what `world`, its declared fields and `runtime`'s resources name, closed over `store`, refreshed now.
    ///
    /// The index's lock is held for the call only.
    pub fn named(&self, world: &World, runtime: &Runtime, store: &AssetStore) -> Arc<NamedSet> {
        let mut index = self.index.lock_recovered();
        index.refresh(world, runtime, store);
        index.named()
    }
}

#[cfg(test)]
mod tests {
    use khora_core::asset::{kinds, AssetHandle, AssetUUID, Material, StandardMaterial};
    use khora_core::renderer::api::gpu_scene::Mesh;

    use super::*;
    use crate::ecs::AssetRef;

    /// **The store's shared index answers as the full scan**, read after read, and is one per store.
    ///
    /// A world names a mesh and a material whose stored copy names a texture;
    /// the mesh is then named again under another uuid.
    #[test]
    fn the_shared_index_answers_as_the_scan() {
        let rock = AssetUUID::new_v5("meshes/rock.obj");
        let stone = AssetUUID::new_v5("meshes/stone.obj");
        let brick = AssetUUID::new_v5("materials/brick.kmat");
        let wall = AssetUUID::new_v5("textures/wall.png");
        let store = AssetStore::new();
        store
            .store::<Box<dyn Material>>()
            .write()
            .expect("the store's lock")
            .insert(
                brick,
                AssetHandle::new(Box::new(StandardMaterial {
                    base_color_texture: Some(wall),
                    ..Default::default()
                }) as Box<dyn Material>),
            );
        let runtime = Runtime::default();
        let mut world = World::new();
        let entity = world.spawn((
            AssetRef::<Mesh>::Asset(rock),
            AssetRef::<Box<dyn Material>>::Asset(brick),
        ));
        assert!(
            Arc::ptr_eq(
                &store.ledger::<SharedNamedIndex>(),
                &store.ledger::<SharedNamedIndex>()
            ),
            "one shared index per store"
        );

        let named = store
            .ledger::<SharedNamedIndex>()
            .named(&world, &runtime, &store);
        assert_eq!(*named, NamedSet::scan(&world, &runtime, &store));
        assert!(named.names(wall, kinds::TEXTURE), "the material's texture");

        world.end_run();
        world.set_component(entity, AssetRef::<Mesh>::Asset(stone));
        let named = store
            .ledger::<SharedNamedIndex>()
            .named(&world, &runtime, &store);
        assert_eq!(*named, NamedSet::scan(&world, &runtime, &store));
        assert!(named.names(stone, kinds::MESH) && !named.names(rock, kinds::MESH));
    }
}
