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
    let gpu = FakeGpu::new();
    let mut world = World::new();
    let uuid = AssetUUID::new();
    let material = GpuMaterial {
        base_color_view: Some(made_texture(&gpu).view),
        ..made_material(&gpu)
    };
    let mesh = made_mesh(&gpu);
    let buffers = HashSet::from([
        material.uniform_buffer.0,
        mesh.vertex_buffer.0,
        mesh.index_buffer.0,
    ]);
    cache(&store, uuid, material.clone());
    cache(&store, uuid, mesh);
    spawn_material_ref(&mut world, uuid);
    spawn_mesh_ref(&mut world, uuid);
    let runtime = runtime_with(&store, &gpu);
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
        HashSet::from_iter(gpu.destroyed_of(GpuKind::Buffer)),
        buffers,
        "the material's uniform buffer and the mesh's two buffers"
    );
    assert_eq!(
        gpu.destroyed_of(GpuKind::BindGroup),
        vec![material.bind_group.0]
    );
    assert!(
        gpu.destroyed_of(GpuKind::Texture).is_empty(),
        "the material owns no texture"
    );
    assert!(
        gpu.destroyed_of(GpuKind::TextureView).is_empty(),
        "the view the material binds is its texture's copy"
    );
    assert_eq!(retired_materials(&store), 0, "nothing is freed twice");
    assert_eq!(retired_meshes(&store), 0, "nothing is freed twice");
    assert_eq!(eviction.last_evicted_count(), 2);
}

#[test]
fn retired_resources_are_freed_beyond_the_orphan_budget() {
    let store = AssetStore::new();
    let gpu = FakeGpu::new();
    let mut world = World::new();
    let uuids: Vec<AssetUUID> = (0..3).map(|_| AssetUUID::new()).collect();
    for uuid in &uuids {
        cache(&store, *uuid, made_mesh(&gpu));
    }
    let mut runtime = runtime_with(&store, &gpu);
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
        gpu.destroyed_of(GpuKind::Buffer).len(),
        6,
        "the three retired meshes are all freed in one tick"
    );
    assert_eq!(retired_meshes(&store), 0);
    assert_eq!(eviction.last_evicted_count(), 3);
}

#[test]
fn retiring_a_mesh_leaves_the_material_of_the_same_uuid() {
    let store = AssetStore::new();
    let gpu = FakeGpu::new();
    let mut world = World::new();
    let uuid = AssetUUID::new();
    cache(&store, uuid, made_mesh(&gpu));
    cache(&store, uuid, made_material(&gpu));

    run_meshes(&mut world, &runtime_with(&store, &gpu));

    assert_eq!(mesh_count(&store), 0, "the mesh leaves the store");
    assert_eq!(material_count(&store), 1, "the material stays");
    assert_eq!(retired_meshes(&store), 1);
}

#[test]
fn retiring_a_material_leaves_the_mesh_of_the_same_uuid() {
    let store = AssetStore::new();
    let gpu = FakeGpu::new();
    let mut world = World::new();
    let uuid = AssetUUID::new();
    cache(&store, uuid, made_mesh(&gpu));
    cache(&store, uuid, made_material(&gpu));
    let runtime = runtime_with(&store, &gpu);

    run_materials(&mut world, &runtime);
    run_materials(&mut world, &runtime);

    assert_eq!(material_count(&store), 0, "the material leaves the store");
    assert_eq!(mesh_count(&store), 1, "the mesh stays");
    assert_eq!(retired_materials(&store), 1, "queued once");
}
