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

use std::sync::{Arc, Mutex};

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
use khora_sdk::{EngineCore, GameWorld, LivenessConfig};

use crate::render_doubles::{insert_frame_context, install_renderer, QueueLog, RecordingRenderer};

/// The scope the next level's assets are pinned under.
const LEVEL2: &str = "level2";

/// How many frames a test runs while it expects the store to keep a copy.
const FRAMES_KEPT: usize = 10;

/// How many frames an unpinned copy may take to be freed under a zero sleep.
const FRAMES_TO_FREE: usize = 10;

/// A liveness under which a copy nothing names is freed by the first maintenance that sees it.
fn zero_sleep() -> LivenessConfig {
    LivenessConfig {
        min_dormant_runs: 0,
        max_dormant_seconds: 0.0,
        ..LivenessConfig::default()
    }
}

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

/// Returns the engine's asset store.
fn engine_store<A: khora_sdk::EngineApp>(engine: &EngineCore<A>) -> AssetStore {
    engine
        .runtime()
        .resources
        .get::<AssetStore>()
        .expect("the engine's asset store")
        .clone()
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

/// What an app's setup made: the entity drawn with a mesh made in code, and that mesh.
type Made = Arc<Mutex<Option<(EntityId, AssetRef<Mesh>)>>>;

/// An app whose setup draws one entity with a mesh made in code and pins that
/// mesh under `"level"`, and whose `provide` installs a zero sleep.
struct PinsInSetup {
    made: Made,
}

impl khora_sdk::PhaseProvider for PinsInSetup {}
impl khora_sdk::EngineApp for PinsInSetup {
    fn window_config() -> khora_sdk::WindowConfig {
        khora_sdk::WindowConfig::default()
    }
    fn new() -> Self {
        PinsInSetup {
            made: Arc::default(),
        }
    }
    fn setup(&mut self, world: &mut GameWorld, _runtime: &Runtime) {
        let mesh = world
            .add_asset(triangle(0.0))
            .expect("a mesh is a registered kind");
        let entity = world.spawn((
            Transform::identity(),
            GlobalTransform::identity(),
            mesh.clone(),
        ));
        world.pin("level", &mesh);
        *self.made.lock().expect("the mesh made in setup") = Some((entity, mesh));
    }
    fn update(&mut self, _world: &mut GameWorld, _inputs: &[khora_sdk::InputEvent]) {}
    fn provide(&self, runtime: &mut Runtime) {
        runtime.resources.insert(zero_sleep());
    }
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
    let made: Made = Arc::default();
    let mut engine = EngineCore::<PinsInSetup>::new();
    engine.bootstrap(
        PinsInSetup {
            made: Arc::clone(&made),
        },
        Runtime::new(),
    );
    let store = engine_store(&engine);
    let (entity, mesh) = made
        .lock()
        .expect("the mesh made in setup")
        .clone()
        .expect("setup made a mesh");
    engine.tick();
    assert!(holds_mesh(&store, &mesh), "the premise: the mesh is stored");

    assert!(engine
        .game_world_mut()
        .expect("a game world")
        .despawn(entity));
    for frame in 0..FRAMES_KEPT {
        engine.tick();
        assert!(
            holds_mesh(&store, &mesh),
            "frame {frame}: no entity names the pinned mesh, and it stays"
        );
    }

    engine
        .game_world_mut()
        .expect("a game world")
        .unpin("level");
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
#[derive(Clone)]
struct Levels {
    /// Named by the first level only.
    a: AssetRef<Mesh>,
    /// Named by both levels.
    b: AssetRef<Mesh>,
    /// The first level's entities.
    level1: Vec<EntityId>,
}

/// An app whose setup makes two meshes and draws the first level with them,
/// and whose `provide` installs a zero sleep.
struct TwoLevels {
    levels: Arc<Mutex<Option<Levels>>>,
}

impl khora_sdk::PhaseProvider for TwoLevels {}
impl khora_sdk::EngineApp for TwoLevels {
    fn window_config() -> khora_sdk::WindowConfig {
        khora_sdk::WindowConfig::default()
    }
    fn new() -> Self {
        TwoLevels {
            levels: Arc::default(),
        }
    }
    fn setup(&mut self, world: &mut GameWorld, _runtime: &Runtime) {
        let [a, b] = [0.0, 1.0].map(|x| {
            world
                .add_asset(triangle(x))
                .expect("a mesh is a registered kind")
        });
        let level1 = [&a, &b]
            .map(|mesh| {
                world.spawn((
                    Transform::identity(),
                    GlobalTransform::identity(),
                    mesh.clone(),
                ))
            })
            .to_vec();
        *self.levels.lock().expect("the levels") = Some(Levels { a, b, level1 });
    }
    fn update(&mut self, _world: &mut GameWorld, _inputs: &[khora_sdk::InputEvent]) {}
    fn provide(&self, runtime: &mut Runtime) {
        runtime.resources.insert(zero_sleep());
    }
}

/// **A level transition keeps the assets both levels share, and frees the others.**
///
/// The first level draws meshes A and B, both made resident on the GPU. The
/// second level is loaded: its own mesh C is made, and its meshes, B and C,
/// are pinned; then the first level is despawned under a zero sleep. B keeps its stored value and its very GPU
/// copy every frame, never made again; A's stored value and GPU copy go.
#[test]
fn a_level_transition_keeps_the_shared_assets() {
    let levels: Arc<Mutex<Option<Levels>>> = Arc::default();
    let mut runtime = Runtime::new();
    insert_frame_context(&mut runtime);
    let (renderer, _prepared) = RecordingRenderer::into_target(800, 600);
    install_renderer(&mut runtime, renderer);
    runtime
        .backends
        .insert(Arc::new(QueueLog::default()) as Arc<dyn GraphicsDevice>);
    let mut engine = EngineCore::<TwoLevels>::new();
    engine.bootstrap(
        TwoLevels {
            levels: Arc::clone(&levels),
        },
        runtime,
    );
    let frame_runtime = Arc::clone(engine.runtime());
    engine.tick_with_runtime(Arc::clone(&frame_runtime));
    let store = engine_store(&engine);
    let Levels { a, b, level1 } = levels
        .lock()
        .expect("the levels")
        .clone()
        .expect("setup made the levels");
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
