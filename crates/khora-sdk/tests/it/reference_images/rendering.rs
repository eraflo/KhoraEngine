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

use super::drawn_image::{Image, SIZE};
use super::scene::{Scene, SceneApp};
use khora_sdk::khora_core::agent::gorna::AdaptationMode;
use khora_sdk::khora_core::asset::Material;
use khora_sdk::khora_core::renderer::api::device::{
    GraphicsAdapterInfo, GraphicsBackendType, RendererDeviceType,
};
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
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a scene may take to become still; a scene that never does is broken.
const PATIENCE: Duration = Duration::from_secs(120);

type SharedRenderer = Arc<Mutex<Box<dyn RenderSystem>>>;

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

/// Returns why `got` is not the adapter `asked` for, or `None` when it is.
pub fn wrong_adapter(asked: OffscreenAdapter, got: &GraphicsAdapterInfo) -> Option<String> {
    let is_software = got.device_type == RendererDeviceType::Cpu;
    let on_vulkan = got.backend_type == GraphicsBackendType::Vulkan;
    let (is_right, wanted) = match asked {
        OffscreenAdapter::Software => (is_software, "WARP was asked for"),
        _ => (
            on_vulkan && !is_software,
            "KHORA_RENDER_ADAPTER asks for this machine's card, on Vulkan as a player's window",
        ),
    };
    let GraphicsAdapterInfo {
        name, backend_type, ..
    } = got;
    (!is_right).then(|| format!("{wanted}; the engine got `{name}` on {backend_type:?}"))
}

/// Boots the engine as a windowed game does, on an offscreen renderer, its families held at `scene`'s levels.
fn boot(scene: &Scene, adapter: OffscreenAdapter) -> (EngineCore<SceneApp>, SharedRenderer) {
    let offscreen = OffscreenRenderSystem::new(SIZE, adapter)
        .unwrap_or_else(|error| panic!("no {adapter:?} renderer: {error}"));
    let got = (offscreen.get_adapter_info()).expect("the renderer says what draws");
    if let Some(why) = wrong_adapter(adapter, &got) {
        panic!("{why}");
    }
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

/// Returns whether each family of `scene`'s levels last ran the level it is held at, to its end.
///
/// A lane that failed names its level all the same, over an image it did not draw.
fn is_on_its_levels(engine: &EngineCore<SceneApp>, scene: &Scene) -> bool {
    let dcc = engine.dcc().expect("the engine booted");
    let registry = dcc.agent_registry().lock_recovered();
    scene.levels.iter().all(|(family, level)| {
        (registry.get_by_id(*family))
            .map(|agent| agent.lock_recovered().report())
            .is_some_and(|report| report.row == *level && report.message.is_none())
    })
}

/// Returns the image the renderer drew last.
fn read(renderer: &SharedRenderer) -> Image {
    let renderer = renderer.lock_recovered();
    let offscreen = (renderer.as_any().downcast_ref::<OffscreenRenderSystem>())
        .expect("the renderer is the offscreen one");
    let rgba = offscreen.read_pixels().expect("the image reads back");
    Image::new(rgba)
}
