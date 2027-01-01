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

//! An asset a game pins with `GameWorld::pin` stays in memory with no entity
//! naming it, until its scope is unpinned; an app sets how long what nothing
//! names sleeps by providing a `LivenessConfig`.

use std::sync::Arc;

use khora_sdk::khora_core::ecs::entity::EntityId;
use khora_sdk::khora_core::math::{Aabb, Vec3};
use khora_sdk::khora_core::renderer::api::gpu_scene::{GpuMesh, Mesh};
use khora_sdk::khora_core::renderer::api::pipeline::PrimitiveTopology;
use khora_sdk::khora_core::renderer::api::resource::BufferId;
use khora_sdk::khora_core::renderer::GraphicsDevice;
use khora_sdk::khora_core::sync::RwLockExt;
use khora_sdk::khora_core::Runtime;
use khora_sdk::khora_data::ecs::AssetRef;
use khora_sdk::khora_data::AssetStore;
use khora_sdk::prelude::ecs::{GlobalTransform, Transform};
use khora_sdk::GameWorld;
use khora_testkit::FakeGpu;

use crate::render_doubles::{insert_frame_context, install_renderer, RecordingRenderer};
use crate::rig::{boot_setting_up, resource, world, App};

/// The scope the next level's assets are pinned under.
const LEVEL2: &str = "level2";

/// How many frames a test runs while it expects the store to keep a copy.
const FRAMES_KEPT: usize = 10;

/// How many frames an unpinned copy may take to be freed under a zero sleep.
const FRAMES_TO_FREE: usize = 10;

/// One indexed triangle in the XY plane, offset by `x` so each mesh differs.
fn triangle(x: f32) -> Mesh {
    let positions = vec![Vec3::new(x, 0.0, 0.0), Vec3::X, Vec3::Y];
    let bounding_box = Aabb::from_points(&positions).expect("three points bound a box");
    Mesh {
        positions,
        normals: None,
        tex_coords: None,
        tangents: None,
        colors: None,
        indices: Some(vec![0, 1, 2]),
        primitive_type: PrimitiveTopology::TriangleList,
        bounding_box,
    }
}

/// Returns whether `store` holds a mesh, on the CPU, under `mesh`'s uuid.
fn holds_mesh(store: &AssetStore, mesh: &AssetRef<Mesh>) -> bool {
    store
        .store::<Mesh>()
        .read_recovered()
        .contains(&mesh.uuid())
}

/// Returns the vertex buffer of the GPU copy `store` holds of `mesh`, if any.
fn gpu_copy(store: &AssetStore, mesh: &AssetRef<Mesh>) -> Option<BufferId> {
    store
        .store::<GpuMesh>()
        .read_recovered()
        .get(&mesh.uuid())
        .map(|copy| copy.vertex_buffer)
}

/// **A pinned mesh made in code stays with no entity naming it, and goes once unpinned.**
///
/// The app pins the mesh it draws, and provides a liveness under which what
/// nothing names is freed at once. Its entity despawned, the mesh stays in
/// the engine's store frame after frame. Unpinned, it is freed within a few
/// frames: the eviction reads the provided liveness, where the default would
/// keep it thirty seconds.
#[test]
fn a_made_mesh_pinned_survives_without_an_entity() {
    let (mut engine, (entity, mesh)) =
        boot_setting_up(App::freeing_at_once(), Runtime::new(), |world, _| {
            let mesh = world
                .add_asset(triangle(0.0))
                .expect("a mesh is a registered kind");
            let entity = world.spawn((
                Transform::identity(),
                GlobalTransform::identity(),
                mesh.clone(),
            ));
            world.pin("level", &mesh);
            (entity, mesh)
        });
    let store = resource::<AssetStore>(engine.runtime());
    engine.tick();
    assert!(holds_mesh(&store, &mesh), "the premise: the mesh is stored");

    assert!(world(&mut engine).despawn(entity));
    for frame in 0..FRAMES_KEPT {
        engine.tick();
        assert!(
            holds_mesh(&store, &mesh),
            "frame {frame}: no entity names the pinned mesh, and it stays"
        );
    }

    world(&mut engine).unpin("level");
    let freed = (0..FRAMES_TO_FREE).any(|_| {
        engine.tick();
        !holds_mesh(&store, &mesh)
    });
    assert!(
        freed,
        "unpinned and named by nothing, the mesh is not freed within {FRAMES_TO_FREE} frames \
         under the provided zero sleep"
    );
}

/// The first level's meshes and entities.
struct Levels {
    /// Named by the first level only.
    a: AssetRef<Mesh>,
    /// Named by both levels.
    b: AssetRef<Mesh>,
    /// The first level's entities.
    level1: [EntityId; 2],
}

/// **A level transition keeps the assets both levels share, and frees the others.**
///
/// The first level draws meshes A and B, both made resident on the GPU. The
/// second level is loaded: its own mesh C is made, and its meshes, B and C,
/// are pinned; then the first level is despawned under a zero sleep. B keeps its stored value and its very GPU
/// copy every frame, never made again; A's stored value and GPU copy go.
#[test]
fn a_level_transition_keeps_the_shared_assets() {
    let mut runtime = Runtime::new();
    insert_frame_context(&mut runtime);
    let renderer = RecordingRenderer::into_target(800, 600);
    install_renderer(&mut runtime, renderer);
    runtime
        .backends
        .insert(Arc::new(FakeGpu::new()) as Arc<dyn GraphicsDevice>);
    let setup = |world: &mut GameWorld, _: &Runtime| {
        let [a, b] = [0.0, 1.0].map(|x| {
            world
                .add_asset(triangle(x))
                .expect("a mesh is a registered kind")
        });
        let level1 = [&a, &b].map(|mesh| {
            world.spawn((
                Transform::identity(),
                GlobalTransform::identity(),
                mesh.clone(),
            ))
        });
        Levels { a, b, level1 }
    };
    let (mut engine, levels) = boot_setting_up(App::freeing_at_once(), runtime, setup);
    let frame_runtime = Arc::clone(engine.runtime());
    engine.tick_with_runtime(Arc::clone(&frame_runtime));
    let store = resource::<AssetStore>(engine.runtime());
    let Levels { a, b, level1 } = levels;
    let shared_copy = gpu_copy(&store, &b).expect("the premise: B is resident on the GPU");
    assert!(
        gpu_copy(&store, &a).is_some(),
        "the premise: A is resident on the GPU"
    );

    let world = engine.game_world_mut().expect("a game world");
    let c = world
        .add_asset(triangle(2.0))
        .expect("a mesh is a registered kind");
    world.pin(LEVEL2, &b);
    world.pin(LEVEL2, &c);
    for entity in level1 {
        assert!(world.despawn(entity), "a first-level entity is despawned");
    }
    for frame in 0..FRAMES_KEPT {
        engine.tick_with_runtime(Arc::clone(&frame_runtime));
        assert!(
            holds_mesh(&store, &b) && holds_mesh(&store, &c),
            "frame {frame}: the second level's meshes stay stored"
        );
        assert_eq!(
            gpu_copy(&store, &b),
            Some(shared_copy),
            "frame {frame}: the shared mesh keeps its GPU copy, never made again"
        );
    }

    assert_eq!(
        gpu_copy(&store, &a),
        None,
        "the first level's own mesh loses its GPU copy"
    );
    assert!(
        !holds_mesh(&store, &a),
        "the first level's own mesh leaves the store"
    );
}
