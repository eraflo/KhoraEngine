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

//! Orphans: a GPU copy no entity names is evicted, within the budget of a
//! call.

use super::*;

#[test]
fn keeps_referenced_material_evicts_orphan() {
    let store = AssetStore::new();
    let mut world = World::new();

    let live = AssetUUID::new();
    let orphan = AssetUUID::new();
    cache_material(&store, live);
    cache_material(&store, orphan);
    spawn_material_ref(&mut world, live);
    let mut eviction = AssetEviction::new();

    eviction.tick(
        &world,
        &runtime_with(&store, Arc::new(DestroyRecorder::default())),
    );

    assert_eq!(
        eviction.last_evicted_count(),
        1,
        "exactly the orphan is removed"
    );
    assert_eq!(material_count(&store), 1, "cache no longer grows unbounded");
    assert!(
        store.store::<GpuMaterial>().read().unwrap().contains(&live),
        "the referenced material stays cached"
    );
}

#[test]
fn nothing_evicted_when_all_referenced() {
    let store = AssetStore::new();
    let mut world = World::new();
    let a = AssetUUID::new();
    let b = AssetUUID::new();
    cache_material(&store, a);
    cache_material(&store, b);
    spawn_material_ref(&mut world, a);
    spawn_material_ref(&mut world, b);
    let mut eviction = AssetEviction::new();

    eviction.tick(
        &world,
        &runtime_with(&store, Arc::new(DestroyRecorder::default())),
    );

    assert_eq!(eviction.last_evicted_count(), 0);
    assert_eq!(material_count(&store), 2);
}

#[test]
fn despawn_makes_material_evictable() {
    let store = AssetStore::new();
    let mut world = World::new();
    let uuid = AssetUUID::new();
    cache_material(&store, uuid);
    let runtime = runtime_with(&store, Arc::new(DestroyRecorder::default()));
    let mut eviction = AssetEviction::new();

    // Spawn then despawn: the scan skips the orphaned row, so the UUID is
    // out of use and becomes evictable.
    let entity = spawn_material_ref(&mut world, uuid);
    eviction.tick(&world, &runtime);
    assert_eq!(material_count(&store), 1, "named: kept");

    world.despawn(entity);
    eviction.tick(&world, &runtime);
    assert_eq!(eviction.last_evicted_count(), 1);
    assert_eq!(material_count(&store), 0);
}

#[test]
fn budget_bounds_evictions_per_call() {
    let store = AssetStore::new();
    let world = World::new();
    for _ in 0..5 {
        cache_material(&store, AssetUUID::new());
    }
    let mut runtime = runtime_with(&store, Arc::new(DestroyRecorder::default()));
    runtime.resources.insert(LivenessConfig {
        min_dormant_runs: 0,
        max_dormant_seconds: 0.0,
        frees_per_run: 2,
    });
    let mut eviction = AssetEviction::new();

    // No live refs → all 5 are orphans, but `frees_per_run` caps the batch.
    eviction.tick(&world, &runtime);

    assert_eq!(eviction.last_evicted_count(), 2);
    assert_eq!(
        material_count(&store),
        3,
        "leftover orphans stay for next frame"
    );
}

/// **An orphaned GPU mesh is evicted; a named one is kept.**
#[test]
fn evicts_orphaned_mesh_and_respects_liveness() {
    let store = AssetStore::new();
    let mut world = World::new();
    let live = AssetUUID::new();
    let orphan = AssetUUID::new();
    cache_mesh(&store, live);
    cache_mesh(&store, orphan);
    spawn_mesh_ref(&mut world, live);
    let mut eviction = AssetEviction::new();

    eviction.tick(
        &world,
        &runtime_with(&store, Arc::new(DestroyRecorder::default())),
    );

    assert_eq!(
        eviction.last_evicted_count(),
        1,
        "the orphan alone is freed"
    );
    assert_eq!(mesh_count(&store), 1);
    assert!(store.store::<GpuMesh>().read().unwrap().contains(&live));
}

/// **Evicting a material leaves its specular maps' views to their textures.**
///
/// The material gives back its bind group and its buffer; the views it
/// binds are its textures' shared copies, which it does not own.
#[test]
fn evicting_a_material_leaves_its_specular_maps_views_to_their_textures() {
    use khora_core::renderer::api::resource::TextureViewId;

    use crate::gpu::tests::device::RecordingDevice;

    let store = AssetStore::new();
    let world = World::new();
    store.store::<GpuMaterial>().write().unwrap().insert(
        AssetUUID::new(),
        AssetHandle::new(GpuMaterial {
            uniform_buffer: BufferId(60),
            bind_group: BindGroupId(61),
            specular_view: Some(TextureViewId(71)),
            specular_color_view: Some(TextureViewId(72)),
            ..material_stub()
        }),
    );
    let device = Arc::new(RecordingDevice::default());

    AssetEviction::new().tick(&world, &runtime_with(&store, device.clone()));

    assert_eq!(material_count(&store), 0, "the orphan is evicted");
    assert_eq!(device.destroyed_bind_groups(), vec![BindGroupId(61)]);
    assert_eq!(device.destroyed_buffers(), vec![BufferId(60)]);
    assert!(
        device.destroyed_views().is_empty(),
        "the views are the textures' copies: {:?}",
        device.destroyed_views()
    );
    assert!(device.destroyed_textures().is_empty());
}
