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

//! The whole engine drawing a scene without a window, until its image is still.

use super::scene::{Scene, SceneApp};
use khora_sdk::khora_core::agent::gorna::AdaptationMode;
use khora_sdk::khora_core::asset::Material;
use khora_sdk::khora_core::math::Extent2D;
use khora_sdk::khora_core::renderer::api::frame::FrameContext;
use khora_sdk::khora_core::renderer::api::gpu_scene::GpuMesh;
use khora_sdk::khora_core::renderer::api::material::GpuMaterial;
use khora_sdk::khora_core::sync::{LockExt, RwLockExt};
use khora_sdk::khora_data::ecs::AssetRef;
use khora_sdk::khora_data::IblBaker;
use khora_sdk::{
    EngineCore, HostMonitors, LayoutSystem, Mesh, OffscreenAdapter, OffscreenRenderSystem,
    PipelineSystem, RenderSystem, Runtime, TaffyLayoutSystem, WgpuPipelineSystem, PRIMARY_VIEWPORT,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The size every scene is drawn at.
pub const SIZE: Extent2D = Extent2D {
    width: 320,
    height: 180,
};

/// How long a scene may take to become still; a scene that never does is broken.
const PATIENCE: Duration = Duration::from_secs(120);

type SharedRenderer = Arc<Mutex<Box<dyn RenderSystem>>>;

/// What a scene looks like once it is still: RGBA8 rows from the top.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    pub rgba: Vec<u8>,
}

impl Image {
    /// Writes the image as `target/render/<scene>/got.png` and returns its path.
    pub fn save_as_got(&self, scene: &Scene) -> PathBuf {
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/render")
            .join(scene.name);
        std::fs::create_dir_all(&folder).expect("the image's folder is made");
        let path = folder.join("got.png");
        image::save_buffer(
            &path,
            &self.rgba,
            SIZE.width,
            SIZE.height,
            image::ColorType::Rgba8,
        )
        .expect("the image is written");
        path
    }

    /// Returns how many colours the image holds.
    pub fn colours(&self) -> usize {
        let texels = self.rgba.as_chunks::<4>().0.iter();
        texels.collect::<std::collections::HashSet<_>>().len()
    }
}

/// Draws `scene` on `adapter` until it is loaded, on its levels, and two frames in a row are the same.
///
/// # Panics
///
/// Panics when there is no such adapter, or when the scene is not still in time.
pub fn draw(scene: &Scene, adapter: OffscreenAdapter) -> Image {
    let (mut engine, renderer) = boot(scene, adapter);
    let deadline = Instant::now() + PATIENCE;
    let mut last = None;
    while Instant::now() < deadline {
        engine.tick();
        if !is_loaded(&mut engine) || !is_on_its_levels(&engine, scene) {
            last = None;
            continue;
        }
        let image = read(&renderer);
        if last.as_ref() == Some(&image) {
            engine.shutdown();
            return image;
        }
        last = Some(image);
    }
    panic!(
        "`{}` is not still after {PATIENCE:?}: loaded {}, on its levels {}",
        scene.name,
        is_loaded(&mut engine),
        is_on_its_levels(&engine, scene),
    );
}

/// Boots the engine as a windowed game does, on an offscreen renderer, its families held at `scene`'s levels.
fn boot(scene: &Scene, adapter: OffscreenAdapter) -> (EngineCore<SceneApp>, SharedRenderer) {
    let offscreen = OffscreenRenderSystem::new(SIZE, adapter)
        .unwrap_or_else(|error| panic!("no {adapter:?} renderer: {error}"));
    let mut runtime = Runtime::new();
    runtime.resources.insert(PRIMARY_VIEWPORT);
    runtime.resources.insert(Arc::new(FrameContext::new()));
    runtime.resources.insert(HostMonitors(Vec::new()));
    runtime.backends.insert(offscreen.graphics_device());
    let renderer: SharedRenderer = Arc::new(Mutex::new(Box::new(offscreen)));
    runtime.backends.insert(Arc::clone(&renderer));
    let pipelines: Arc<dyn PipelineSystem> =
        Arc::new(WgpuPipelineSystem::new().expect("the shaders compose"));
    runtime.resources.insert(pipelines);
    let layout: Box<dyn LayoutSystem> = Box::new(TaffyLayoutSystem::new());
    runtime.backends.insert(Arc::new(Mutex::new(layout)));

    let mut engine = EngineCore::new();
    engine.bootstrap(SceneApp::showing(scene), runtime);
    let dcc = engine.dcc().expect("the engine booted");
    for (family, level) in scene.levels {
        dcc.set_adaptation_mode(*family, AdaptationMode::Manual(*level));
    }
    (engine, renderer)
}

/// Returns whether the GPU holds every mesh and material the world names, and the baked sky light.
fn is_loaded(engine: &mut EngineCore<SceneApp>) -> bool {
    let baker = engine.runtime().resources.get::<IblBaker>();
    let mut loaded = baker.is_some_and(IblBaker::is_baked);
    engine.with_app_and_world(|_, world| {
        let meshes = world.assets().store::<GpuMesh>();
        let materials = world.assets().store::<GpuMaterial>();
        let (meshes, materials) = (meshes.read_recovered(), materials.read_recovered());
        loaded &= (world.query::<(&AssetRef<Mesh>,)>())
            .all(|(mesh,)| meshes.contains(&mesh.uuid()))
            && (world.query::<(&AssetRef<Box<dyn Material>>,)>())
                .all(|(material,)| materials.contains(&material.uuid()));
    });
    loaded
}

/// Returns whether each family of `scene`'s levels last ran the level it is held at.
fn is_on_its_levels(engine: &EngineCore<SceneApp>, scene: &Scene) -> bool {
    let dcc = engine.dcc().expect("the engine booted");
    let registry = dcc.agent_registry().lock_recovered();
    scene.levels.iter().all(|(family, level)| {
        (registry.get_by_id(*family))
            .is_some_and(|agent| agent.lock_recovered().report().row == *level)
    })
}

/// Returns the image the renderer drew last.
fn read(renderer: &SharedRenderer) -> Image {
    let renderer = renderer.lock_recovered();
    let offscreen = (renderer.as_any().downcast_ref::<OffscreenRenderSystem>())
        .expect("the renderer is the offscreen one");
    let rgba = offscreen.read_pixels().expect("the image reads back");
    Image { rgba }
}
