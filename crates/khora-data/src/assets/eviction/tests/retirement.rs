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

//! Retirement: a retired GPU copy is freed on the next tick, beyond the
//! orphan budget, and only for its own kind.

use super::*;

/// The retired copies are freed even though entities still name their
/// uuid: they wait for a fresh copy, not for the old resources. Each is
/// freed through its residency's release: a material gives back its bind
/// group and buffer, not the view it binds.
#[test]
fn tick_frees_the_retired_resources() {
    let store = AssetStore::new();
    let mut world = World::new();
    let uuid = AssetUUID::new();
    store
        .store::<GpuMaterial>()
        .write()
        .unwrap()
        .insert(uuid, AssetHandle::new(textured_material(10)));
    store
        .store::<GpuMesh>()
        .write()
        .unwrap()
        .insert(uuid, AssetHandle::new(mesh_with_buffers(20, 21)));
    spawn_material_ref(&mut world, uuid);
    spawn_mesh_ref(&mut world, uuid);
    let device = Arc::new(DestroyRecorder::default());
    let runtime = runtime_with(&store, device.clone());
    let mut eviction = AssetEviction::new();

    run_materials(&mut world, &runtime);
    run_meshes(&mut world, &runtime);
    assert_eq!(
        retired_materials(&store),
        1,
        "the premise: the material is retired"
    );
    assert_eq!(
        retired_meshes(&store),
        1,
        "the premise: the mesh is retired"
    );
    eviction.tick(&world, &runtime);

    assert_eq!(
        device.buffers(),
        HashSet::from([BufferId(10), BufferId(20), BufferId(21)]),
        "the material's uniform buffer and the mesh's two buffers"
    );
    assert_eq!(device.bind_groups(), vec![BindGroupId(11)]);
    assert!(device.textures().is_empty(), "the material owns no texture");
    assert!(
        device.views().is_empty(),
        "the view the material binds is its texture's copy"
    );
    assert_eq!(retired_materials(&store), 0, "nothing is freed twice");
    assert_eq!(retired_meshes(&store), 0, "nothing is freed twice");
    assert_eq!(eviction.last_evicted_count(), 2);
}

#[test]
fn retired_resources_are_freed_beyond_the_orphan_budget() {
    let store = AssetStore::new();
    let mut world = World::new();
    let uuids: Vec<AssetUUID> = (0..3).map(|_| AssetUUID::new()).collect();
    for (i, uuid) in uuids.iter().enumerate() {
        store.store::<GpuMesh>().write().unwrap().insert(
            *uuid,
            AssetHandle::new(mesh_with_buffers(100 + 2 * i, 101 + 2 * i)),
        );
    }
    let device = Arc::new(DestroyRecorder::default());
    let mut runtime = runtime_with(&store, device.clone());
    runtime.resources.insert(LivenessConfig {
        min_dormant_runs: 0,
        max_dormant_seconds: 0.0,
        frees_per_run: 1,
    });
    run_meshes(&mut world, &runtime);
    assert_eq!(
        retired_meshes(&store),
        3,
        "the premise: the meshes are retired"
    );
    let mut eviction = AssetEviction::new();

    eviction.tick(&world, &runtime);

    assert_eq!(
        device.buffer_destroys(),
        6,
        "the three retired meshes are all freed in one tick"
    );
    assert_eq!(retired_meshes(&store), 0);
    assert_eq!(eviction.last_evicted_count(), 3);
}

#[test]
fn retiring_a_mesh_leaves_the_material_of_the_same_uuid() {
    let store = AssetStore::new();
    let mut world = World::new();
    let uuid = AssetUUID::new();
    cache_mesh(&store, uuid);
    cache_material(&store, uuid);

    run_meshes(
        &mut world,
        &runtime_with(&store, Arc::new(DestroyRecorder::default())),
    );

    assert_eq!(mesh_count(&store), 0, "the mesh leaves the store");
    assert_eq!(material_count(&store), 1, "the material stays");
    assert_eq!(retired_meshes(&store), 1);
}

#[test]
fn retiring_a_material_leaves_the_mesh_of_the_same_uuid() {
    let store = AssetStore::new();
    let mut world = World::new();
    let uuid = AssetUUID::new();
    cache_mesh(&store, uuid);
    cache_material(&store, uuid);
    let runtime = runtime_with(&store, Arc::new(DestroyRecorder::default()));

    run_materials(&mut world, &runtime);
    run_materials(&mut world, &runtime);

    assert_eq!(material_count(&store), 0, "the material leaves the store");
    assert_eq!(mesh_count(&store), 1, "the mesh stays");
    assert_eq!(retired_materials(&store), 1, "queued once");
}
