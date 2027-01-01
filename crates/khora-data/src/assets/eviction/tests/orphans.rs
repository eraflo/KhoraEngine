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
    let gpu = FakeGpu::new();
    let mut world = World::new();

    let live = AssetUUID::new();
    let orphan = AssetUUID::new();
    cache(&store, live, made_material(&gpu));
    cache(&store, orphan, made_material(&gpu));
    spawn_material_ref(&mut world, live);
    let mut eviction = AssetEviction::new();

    eviction.tick(&world, &runtime_with(&store, &gpu));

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
    let gpu = FakeGpu::new();
    let mut world = World::new();
    let a = AssetUUID::new();
    let b = AssetUUID::new();
    cache(&store, a, made_material(&gpu));
    cache(&store, b, made_material(&gpu));
    spawn_material_ref(&mut world, a);
    spawn_material_ref(&mut world, b);
    let mut eviction = AssetEviction::new();

    eviction.tick(&world, &runtime_with(&store, &gpu));

    assert_eq!(eviction.last_evicted_count(), 0);
    assert_eq!(material_count(&store), 2);
}

#[test]
fn despawn_makes_material_evictable() {
    let store = AssetStore::new();
    let gpu = FakeGpu::new();
    let mut world = World::new();
    let uuid = AssetUUID::new();
    cache(&store, uuid, made_material(&gpu));
    let runtime = runtime_with(&store, &gpu);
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
    let gpu = FakeGpu::new();
    let world = World::new();
    for _ in 0..5 {
        cache(&store, AssetUUID::new(), made_material(&gpu));
    }
    let mut runtime = runtime_with(&store, &gpu);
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
    let gpu = FakeGpu::new();
    let mut world = World::new();
    let live = AssetUUID::new();
    let orphan = AssetUUID::new();
    cache(&store, live, made_mesh(&gpu));
    cache(&store, orphan, made_mesh(&gpu));
    spawn_mesh_ref(&mut world, live);
    let mut eviction = AssetEviction::new();

    eviction.tick(&world, &runtime_with(&store, &gpu));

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
    let store = AssetStore::new();
    let gpu = FakeGpu::new();
    let world = World::new();
    let material = GpuMaterial {
        specular_view: Some(made_texture(&gpu).view),
        specular_color_view: Some(made_texture(&gpu).view),
        ..made_material(&gpu)
    };
    cache(&store, AssetUUID::new(), material.clone());

    AssetEviction::new().tick(&world, &runtime_with(&store, &gpu));

    assert_eq!(material_count(&store), 0, "the orphan is evicted");
    assert_eq!(
        gpu.destroyed_of(GpuKind::BindGroup),
        vec![material.bind_group.0]
    );
    assert_eq!(
        gpu.destroyed_of(GpuKind::Buffer),
        vec![material.uniform_buffer.0]
    );
    let views = gpu.destroyed_of(GpuKind::TextureView);
    assert!(
        views.is_empty(),
        "the views are the textures' copies: {views:?}"
    );
    assert!(gpu.destroyed_of(GpuKind::Texture).is_empty());
}
