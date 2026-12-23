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

//! The two hot-reload pumps read the engine's one `AssetWatch` — an
//! `Arc<AssetWatch>` in the runtime's resources — and take the root of each
//! change from the change itself: a runtime may watch the engine's shader
//! tree and a project's assets at once, and each pump hears the roots it
//! cares about whatever else is watched.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use khora_core::lane::{OutputDeck, Reserve, Staging};
use khora_core::renderer::api::command::{
    BindGroupDescriptor, BindGroupId, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindGroupLayoutId, CommandBufferId,
};
use khora_core::renderer::api::device::GraphicsAdapterInfo;
use khora_core::renderer::api::pipeline::{
    ComputePipelineDescriptor, ComputePipelineId, ComputePipelineSpec, LayoutKey,
    PipelineLayoutDescriptor, PipelineLayoutId, PipelineSpec, RenderPipelineDescriptor,
    RenderPipelineId,
};
use khora_core::renderer::api::resource::{
    BufferDescriptor, BufferId, SamplerDescriptor, SamplerId, TextureDescriptor, TextureFormat,
    TextureId, TextureViewDescriptor, TextureViewId,
};
use khora_core::renderer::api::shader::{ShaderModuleDescriptor, ShaderModuleId, ShaderVariantKey};
use khora_core::renderer::error::{RenderError, ResourceError};
use khora_core::renderer::traits::{CommandEncoder, GraphicsDevice, PipelineSystem};
use khora_core::Runtime;
use khora_data::ecs::{DataSystemRegistration, World};
use khora_io::asset::AssetWatch;
use khora_script::reload::ScriptReload;

use crate::filed_compiles;

/// How long a save may take to reach a pump.
const MAX_WAIT: Duration = Duration::from_secs(10);

/// The registered data system called `name`.
fn data_system(name: &str) -> &'static DataSystemRegistration {
    inventory::iter::<DataSystemRegistration>
        .into_iter()
        .find(|system| system.name == name)
        .unwrap_or_else(|| panic!("`{name}` is registered"))
}

/// Runs the data system `name` over `runtime` until `done` holds, or the wait
/// ran out. The watch reports from the OS's own thread. After the script
/// pump, what it filed is compiled, as the `loading` family does.
fn run_until(name: &str, runtime: &Runtime, mut done: impl FnMut() -> bool) {
    let system = data_system(name);
    let mut world = World::new();
    let deadline = Instant::now() + MAX_WAIT;
    while !done() && Instant::now() < deadline {
        (system.run)(
            &mut world,
            runtime,
            &mut OutputDeck::new(),
            khora_data::ecs::SystemContext {
                since: khora_data::ecs::Tick(0),
                resumed: false,
                scope: None,
            },
        );
        if name == "script_hot_reload" {
            filed_compiles::compile_filed(runtime);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A runtime holding the engine's watch with every root of `roots` armed, the
/// channel the script pump files into and the reserve the compile stages
/// into.
fn watching(roots: &[&Path]) -> (Runtime, Arc<AssetWatch>) {
    let watch = Arc::new(AssetWatch::default());
    for root in roots {
        watch.watch(root).expect("watches the root");
    }
    let mut runtime = Runtime::default();
    runtime.resources.insert(Arc::clone(&watch));
    filed_compiles::install(&mut runtime);
    std::thread::sleep(Duration::from_millis(150));
    (runtime, watch)
}

/// The modules the compile staged so far, leaving them staged.
fn sent(runtime: &Runtime) -> Vec<String> {
    let reserve = runtime.resources.get::<Reserve>().expect("the reserve");
    let taken = reserve.take::<ScriptReload>();
    let modules = taken.iter().map(|reload| reload.module.clone()).collect();
    let mut staging = Staging::new();
    staging.stage(taken);
    reserve.receive(staging);
    modules
}

/// An assets tree holding `scripts/game/guard.erg`; returns the module's file.
fn assets_with_guard(assets: &Path) -> std::path::PathBuf {
    let game = assets.join("scripts/game");
    std::fs::create_dir_all(&game).expect("makes the script root");
    let guard = game.join("guard.erg");
    std::fs::write(&guard, "behavior Guard { int ticks = 0; }").expect("writes");
    guard
}

// ─── The script pump ────────────────────────────────────────────────────────

/// **A script saved under a watched root is recompiled** — the pump reads
/// the engine's `AssetWatch`, not a watcher of its own.
#[test]
fn the_script_pump_recompiles_a_save_under_a_watched_root() {
    let assets = tempfile::TempDir::new().expect("a temp dir");
    let guard = assets_with_guard(assets.path());
    let (runtime, _watch) = watching(&[assets.path()]);

    std::fs::write(&guard, "behavior Guard { int ticks = 1; }").expect("edits");
    run_until("script_hot_reload", &runtime, || !sent(&runtime).is_empty());

    assert!(
        sent(&runtime)
            .iter()
            .any(|module| module == "game/guard.erg"),
        "the saved module was recompiled: {:?}",
        sent(&runtime)
    );
}

/// **The script root is found under the root the change came from.** The
/// engine's shader tree is watched first, beside the project: a pump that
/// looked for the scripts under the first root it knew would find none and
/// send nothing.
#[test]
fn the_script_pump_compiles_against_the_root_the_change_came_from() {
    let shaders = tempfile::TempDir::new().expect("a temp dir");
    std::fs::create_dir_all(shaders.path().join("lib")).expect("makes a shader tree");
    let assets = tempfile::TempDir::new().expect("a temp dir");
    let guard = assets_with_guard(assets.path());
    let (runtime, _watch) = watching(&[shaders.path(), assets.path()]);

    std::fs::write(&guard, "behavior Guard { int ticks = 2; }").expect("edits");
    run_until("script_hot_reload", &runtime, || !sent(&runtime).is_empty());

    assert_eq!(
        sent(&runtime),
        vec!["game/guard.erg".to_owned()],
        "the module compiled from the project's own script root"
    );
}

/// **A script deleted during a flood is withdrawn by the rescan that
/// follows.** Thousands of files land under the watched root at once, so the
/// root's budget drops events, and a script is deleted while it does: its
/// `Removed` is among those dropped. The rescan that comes once the flood is
/// quiet re-reads every script — the one on disk is compiled again, and the
/// one gone is withdrawn, rather than left running code whose file is gone.
///
/// The root is mounted first, as `scripts::mount` mounts it: its modules
/// recorded in the runtime's `MountedScripts` under the name the watch knows
/// the root by, so the runtime knows `game/gone.erg` is running.
#[test]
fn a_script_deleted_during_a_flood_is_withdrawn_by_the_rescan() {
    use khora_io::script::hot_reload::module_names;
    use khora_io::script::mounted::MountedScripts;

    let assets = tempfile::TempDir::new().expect("a temp dir");
    assets_with_guard(assets.path());
    let gone = assets.path().join("scripts/game/gone.erg");
    std::fs::write(&gone, "behavior Gone { int ticks = 0; }").expect("writes");
    let flood = assets.path().join("flood");
    std::fs::create_dir_all(&flood).expect("makes the flood folder");
    let (mut runtime, watch) = watching(&[assets.path()]);

    let named = watch
        .named(assets.path())
        .unwrap_or_else(|| assets.path().to_path_buf());
    let modules = module_names(&assets.path().join("scripts"));
    assert!(
        modules.iter().any(|module| module == "game/gone.erg"),
        "the mount records the script to be deleted: {modules:?}"
    );
    let mounted = Arc::new(MountedScripts::default());
    mounted.record(&named, modules);
    runtime.resources.insert(mounted);

    for file in 0..3000 {
        std::fs::write(flood.join(format!("f{file}.txt")), b"x").expect("writes");
    }
    std::fs::remove_file(&gone).expect("deletes the script");

    let mut seen: Vec<String> = Vec::new();
    run_until("script_hot_reload", &runtime, || {
        seen = sent(&runtime);
        seen.iter().any(|module| module == "game/guard.erg")
            && seen.iter().any(|module| module == "game/gone.erg")
    });

    assert!(
        seen.iter().any(|module| module == "game/guard.erg"),
        "the rescan reached the script pump: every script on disk compiled again: {seen:?}"
    );
    assert!(
        seen.iter().any(|module| module == "game/gone.erg"),
        "the script deleted during the flood is withdrawn: {seen:?}"
    );
}

// ─── The shader pump ────────────────────────────────────────────────────────

/// A pipeline system that records the overlays it is handed and builds
/// nothing.
#[derive(Default)]
struct RecordingPipelines {
    overlays: Mutex<Vec<(String, String)>>,
}

impl RecordingPipelines {
    fn overlays(&self) -> Vec<(String, String)> {
        self.overlays.lock().expect("the overlay lock").clone()
    }
}

impl PipelineSystem for RecordingPipelines {
    fn layout(
        &self,
        _device: &dyn GraphicsDevice,
        _key: LayoutKey,
        _variant: &ShaderVariantKey,
    ) -> Result<BindGroupLayoutId, RenderError> {
        unreachable!("the shader pump builds no layout")
    }
    fn inline_layout(
        &self,
        _device: &dyn GraphicsDevice,
        _label: &'static str,
        _entries: &[BindGroupLayoutEntry],
    ) -> Result<BindGroupLayoutId, RenderError> {
        unreachable!("the shader pump builds no layout")
    }
    fn pipeline(
        &self,
        _device: &dyn GraphicsDevice,
        _spec: &PipelineSpec,
    ) -> Result<RenderPipelineId, RenderError> {
        unreachable!("the shader pump builds no pipeline")
    }
    fn compute_pipeline(
        &self,
        _device: &dyn GraphicsDevice,
        _spec: &ComputePipelineSpec,
    ) -> Result<ComputePipelineId, RenderError> {
        unreachable!("the shader pump builds no pipeline")
    }
    fn set_overlay_source(&self, logical_path: &str, source: String) {
        self.overlays
            .lock()
            .expect("the overlay lock")
            .push((logical_path.to_owned(), source));
    }
    fn recompose_dirty(&self, _device: &dyn GraphicsDevice) -> Result<(), RenderError> {
        Ok(())
    }
}

/// A device the shader pump only hands on to `recompose_dirty`: it is never
/// asked to do anything.
#[derive(Debug)]
struct UnusedDevice;

impl GraphicsDevice for UnusedDevice {
    fn create_shader_module(
        &self,
        _d: &ShaderModuleDescriptor,
    ) -> Result<ShaderModuleId, ResourceError> {
        unreachable!()
    }
    fn destroy_shader_module(&self, _id: ShaderModuleId) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn create_render_pipeline(
        &self,
        _d: &RenderPipelineDescriptor,
    ) -> Result<RenderPipelineId, ResourceError> {
        unreachable!()
    }
    fn replace_render_pipeline(
        &self,
        _id: RenderPipelineId,
        _d: &RenderPipelineDescriptor,
    ) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn create_pipeline_layout(
        &self,
        _d: &PipelineLayoutDescriptor,
    ) -> Result<PipelineLayoutId, ResourceError> {
        unreachable!()
    }
    fn destroy_render_pipeline(&self, _id: RenderPipelineId) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn create_compute_pipeline(
        &self,
        _d: &ComputePipelineDescriptor,
    ) -> Result<ComputePipelineId, ResourceError> {
        unreachable!()
    }
    fn replace_compute_pipeline(
        &self,
        _id: ComputePipelineId,
        _d: &ComputePipelineDescriptor,
    ) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn destroy_compute_pipeline(&self, _id: ComputePipelineId) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn create_bind_group_layout(
        &self,
        _d: &BindGroupLayoutDescriptor,
    ) -> Result<BindGroupLayoutId, ResourceError> {
        unreachable!()
    }
    fn create_bind_group(&self, _d: &BindGroupDescriptor) -> Result<BindGroupId, ResourceError> {
        unreachable!()
    }
    fn destroy_bind_group_layout(&self, _id: BindGroupLayoutId) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn destroy_bind_group(&self, _id: BindGroupId) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn create_buffer(&self, _d: &BufferDescriptor) -> Result<BufferId, ResourceError> {
        unreachable!()
    }
    fn create_buffer_with_data(
        &self,
        _d: &BufferDescriptor,
        _data: &[u8],
    ) -> Result<BufferId, ResourceError> {
        unreachable!()
    }
    fn destroy_buffer(&self, _id: BufferId) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn write_buffer(&self, _id: BufferId, _offset: u64, _data: &[u8]) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn write_buffer_async<'a>(
        &'a self,
        _id: BufferId,
        _offset: u64,
        _data: &'a [u8],
    ) -> Box<dyn std::future::Future<Output = Result<(), ResourceError>> + Send + 'static> {
        unreachable!()
    }
    fn create_texture(&self, _d: &TextureDescriptor) -> Result<TextureId, ResourceError> {
        unreachable!()
    }
    fn destroy_texture(&self, _id: TextureId) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn write_texture(
        &self,
        _id: TextureId,
        _data: &[u8],
        _bytes_per_row: Option<u32>,
        _offset: khora_core::math::dimension::Origin3D,
        _size: khora_core::math::dimension::Extent3D,
    ) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn create_texture_view(
        &self,
        _id: TextureId,
        _d: &TextureViewDescriptor,
    ) -> Result<TextureViewId, ResourceError> {
        unreachable!()
    }
    fn destroy_texture_view(&self, _id: TextureViewId) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn create_sampler(&self, _d: &SamplerDescriptor) -> Result<SamplerId, ResourceError> {
        unreachable!()
    }
    fn destroy_sampler(&self, _id: SamplerId) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn create_command_encoder(&self, _label: Option<&str>) -> Box<dyn CommandEncoder> {
        unreachable!()
    }
    fn submit_command_buffer(&self, _command_buffer: CommandBufferId) {
        unreachable!()
    }
    fn get_surface_format(&self) -> Option<TextureFormat> {
        unreachable!()
    }
    fn get_surface_size(&self) -> (u32, u32) {
        unreachable!()
    }
    fn get_adapter_info(&self) -> GraphicsAdapterInfo {
        unreachable!()
    }
    fn supports_feature(&self, _feature_name: &str) -> bool {
        unreachable!()
    }
}

/// **A shader saved under a watched root is overlaid** with its new source,
/// under its logical name — the shader pump reads the engine's `AssetWatch`
/// too, the shader tree beside a project's assets as the sandbox watches
/// them.
#[test]
fn the_shader_pump_overlays_a_shader_saved_under_a_watched_root() {
    let shaders = tempfile::TempDir::new().expect("a temp dir");
    let camera = shaders.path().join("lib/std/camera.wgsl");
    std::fs::create_dir_all(camera.parent().expect("a parent")).expect("makes the shader tree");
    std::fs::write(&camera, "// before").expect("writes");
    let assets = tempfile::TempDir::new().expect("a temp dir");
    let (mut runtime, _watch) = watching(&[assets.path(), shaders.path()]);

    let pipelines = Arc::new(RecordingPipelines::default());
    let as_system: Arc<dyn PipelineSystem> = pipelines.clone();
    runtime.resources.insert(as_system);
    let device: Arc<dyn GraphicsDevice> = Arc::new(UnusedDevice);
    runtime.backends.insert(device);

    std::fs::write(&camera, "// after").expect("edits");
    run_until("shader_hot_reload", &runtime, || {
        pipelines
            .overlays()
            .iter()
            .any(|(_, source)| source == "// after")
    });

    assert!(
        pipelines
            .overlays()
            .contains(&("khora::std::camera".to_owned(), "// after".to_owned())),
        "the saved shader was overlaid under its logical name: {:?}",
        pipelines.overlays()
    );
}

/// **A shader saved during a flood is overlaid by the rescan that follows.**
/// Thousands of files land under the shader tree at once, so its budget drops
/// events, and a shader is saved while it does: its change is among those
/// dropped. The rescan that comes once the flood is quiet reads every shader
/// under the root again: the saved one is overlaid with its new source, and
/// one untouched is overlaid too — which only a rescan does.
#[test]
fn a_shader_saved_during_a_flood_is_overlaid_by_the_rescan() {
    let shaders = tempfile::TempDir::new().expect("a temp dir");
    let camera = shaders.path().join("lib/std/camera.wgsl");
    std::fs::create_dir_all(camera.parent().expect("a parent")).expect("makes the shader tree");
    std::fs::write(&camera, "// before").expect("writes");
    std::fs::write(shaders.path().join("lib/std/light.wgsl"), "// light").expect("writes");
    let flood = shaders.path().join("flood");
    std::fs::create_dir_all(&flood).expect("makes the flood folder");
    let (mut runtime, _watch) = watching(&[shaders.path()]);

    let pipelines = Arc::new(RecordingPipelines::default());
    let as_system: Arc<dyn PipelineSystem> = pipelines.clone();
    runtime.resources.insert(as_system);
    let device: Arc<dyn GraphicsDevice> = Arc::new(UnusedDevice);
    runtime.backends.insert(device);

    for file in 0..3000 {
        std::fs::write(flood.join(format!("f{file}.txt")), b"x").expect("writes");
    }
    std::fs::write(&camera, "// after").expect("edits");
    let untouched = ("khora::std::light".to_owned(), "// light".to_owned());
    run_until("shader_hot_reload", &runtime, || {
        let overlays = pipelines.overlays();
        overlays.contains(&("khora::std::camera".to_owned(), "// after".to_owned()))
            && overlays.contains(&untouched)
    });

    assert!(
        pipelines.overlays().contains(&untouched),
        "the rescan reached the shader pump: an untouched shader is read again: {:?}",
        pipelines.overlays()
    );

    assert!(
        pipelines
            .overlays()
            .contains(&("khora::std::camera".to_owned(), "// after".to_owned())),
        "the shader saved during the flood is overlaid: {:?}",
        pipelines.overlays()
    );
}

// ─── The shader pump, at the trust of the project open ──────────────────────

/// A runtime watching a shader tree holding `lib/std/camera.wgsl`, the
/// recording pipeline system and a device installed, the project open at
/// `trust`. Returns the runtime, the watch, the pipelines, the shader file
/// and the folder holding it.
fn shader_tree_at(
    trust: khora_io::trust::ProjectTrust,
) -> (
    Runtime,
    Arc<AssetWatch>,
    Arc<RecordingPipelines>,
    std::path::PathBuf,
    tempfile::TempDir,
) {
    let shaders = tempfile::TempDir::new().expect("a temp dir");
    let camera = shaders.path().join("lib/std/camera.wgsl");
    std::fs::create_dir_all(camera.parent().expect("a parent")).expect("makes the shader tree");
    std::fs::write(&camera, "// before").expect("writes");
    let (mut runtime, watch) = watching(&[shaders.path()]);
    runtime
        .resources
        .insert(Arc::new(khora_io::trust::ProjectTrustState::new(trust)));
    let pipelines = Arc::new(RecordingPipelines::default());
    let as_system: Arc<dyn PipelineSystem> = pipelines.clone();
    runtime.resources.insert(as_system);
    let device: Arc<dyn GraphicsDevice> = Arc::new(UnusedDevice);
    runtime.backends.insert(device);
    (runtime, watch, pipelines, camera, shaders)
}

/// **A project overlay cannot replace a built-in module unless the project
/// is trusted.** A `.wgsl` saved under a watched root maps to a `khora::`
/// module — here `khora::std::camera`, one the engine ships:
/// - while the project open is `Restricted`, the shader pump hands no
///   overlay to the pipeline system at all, though the save reached the
///   watch (a witness subscriber heard it, and the pump ran after);
/// - while it is `Trusted`, the same save is overlaid under the built-in
///   module's name.
#[test]
fn a_project_overlay_cannot_replace_a_builtin_module_unless_trusted() {
    use khora_io::trust::ProjectTrust;

    let (runtime, watch, pipelines, camera, _shaders) = shader_tree_at(ProjectTrust::Restricted);
    std::fs::write(&camera, "// restricted").expect("edits");
    let mut heard = false;
    run_until("shader_hot_reload", &runtime, || {
        heard |= watch
            .poll_for("restricted_overlay_witness")
            .iter()
            .any(|event| event.rel_path.ends_with("camera.wgsl"));
        heard
    });
    assert!(heard, "the premise: the save reached the watch");
    // The pump runs once more after the witness heard the save: the change
    // is retained for it whatever the witness read.
    (data_system("shader_hot_reload").run)(
        &mut World::new(),
        &runtime,
        &mut OutputDeck::new(),
        khora_data::ecs::SystemContext {
            since: khora_data::ecs::Tick(0),
            resumed: false,
            scope: None,
        },
    );
    assert!(
        pipelines.overlays().is_empty(),
        "a restricted project overlays no shader: {:?}",
        pipelines.overlays()
    );

    let (runtime, _watch, pipelines, camera, _shaders) = shader_tree_at(ProjectTrust::Trusted);
    std::fs::write(&camera, "// trusted").expect("edits");
    run_until("shader_hot_reload", &runtime, || {
        pipelines
            .overlays()
            .iter()
            .any(|(_, source)| source == "// trusted")
    });
    assert!(
        pipelines
            .overlays()
            .contains(&("khora::std::camera".to_owned(), "// trusted".to_owned())),
        "a trusted project's overlay replaces the built-in module: {:?}",
        pipelines.overlays()
    );
}
