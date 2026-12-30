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

use super::dependencies::{pipeline_depends_on, resolve_lib_source, resolve_pipeline_source};
use super::*;
use khora_core::renderer::api::command::{BindGroupLayoutDescriptor, BindGroupLayoutId};
use khora_core::renderer::api::pipeline::{
    ComputePipelineDescriptor, ComputePipelineId, ComputePipelineSpec, LayoutSpec,
    MultisampleStateDescriptor, PipelineLayoutDescriptor, PipelineLayoutId,
    PrimitiveStateDescriptor, RenderPipelineDescriptor, RenderPipelineId,
};
use khora_core::renderer::api::resource::SampleCount;
use khora_core::renderer::api::shader::{ShaderDefScalar, ShaderModuleId, ShaderVariantKey};
use khora_core::renderer::error::ResourceError;
use naga::valid::{Capabilities, ValidationFlags, Validator};
use naga_oil::compose::{NagaModuleDescriptor, ShaderDefValue, ShaderType};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

/// Returns the embedded source of the pipeline module `name`.
fn pipeline_source(name: &str) -> &'static str {
    PIPELINE_MODULES
        .iter()
        .find(|(module, _)| *module == name)
        .map(|(_, source)| *source)
        .unwrap_or_else(|| panic!("`{name}` is a registered pipeline"))
}

/// Every registered pipeline composes, validates and emits WGSL at the empty variant.
///
/// Catches import-graph and `#define_import_path` drift at boot, with no GPU.
#[test]
fn composes_every_pipeline() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    let mut inner = sys.inner.lock().unwrap();
    let defs = inner.base_defs.clone();
    for &(name, source) in PIPELINE_MODULES {
        let module = inner
            .composer
            .make_naga_module(NagaModuleDescriptor {
                source,
                file_path: name,
                shader_defs: defs.clone(),
                shader_type: ShaderType::Wgsl,
                ..Default::default()
            })
            .unwrap_or_else(|e| panic!("compose {name}: {e}"));
        let info = Validator::new(ValidationFlags::all(), Capabilities::all())
            .validate(&module)
            .unwrap_or_else(|e| panic!("validate {name}: {e:?}"));
        let _ =
            naga::back::wgsl::write_string(&module, &info, naga::back::wgsl::WriterFlags::empty())
                .unwrap_or_else(|e| panic!("emit {name}: {e}"));
    }
}

/// The lit pipelines compose for every combination of the five `HAS_*` texture flags.
///
/// Each `#ifdef`-gated declaration of the material-textures lib is exercised
/// alone and together, with no GPU.
#[test]
fn composes_lit_pipelines_for_texture_variants() {
    use khora_core::renderer::api::material::bindings::flag;

    let flags = [
        flag::HAS_BASE_COLOR_TEXTURE,
        flag::HAS_METALLIC_ROUGHNESS_TEXTURE,
        flag::HAS_NORMAL_MAP,
        flag::HAS_EMISSIVE_TEXTURE,
        flag::HAS_OCCLUSION_MAP,
    ];
    let lit_pipelines = [
        "khora::pipelines::lit_forward",
        "khora::pipelines::forward_plus",
    ];

    let sys = WgpuPipelineSystem::new().expect("system init");
    let mut inner = sys.inner.lock().unwrap();

    for mask in 0u8..(1 << flags.len()) {
        let mut variant = ShaderVariantKey::empty();
        for (bit, name) in flags.iter().enumerate() {
            if mask & (1 << bit) != 0 {
                variant = variant.flag(name);
            }
        }
        let mut defs = inner.base_defs.clone();
        for (k, v) in variant.defs() {
            if let ShaderDefScalar::Bool(b) = v {
                defs.insert((*k).to_string(), ShaderDefValue::Bool(*b));
            }
        }
        for name in lit_pipelines {
            let source = pipeline_source(name);
            let module = inner
                .composer
                .make_naga_module(NagaModuleDescriptor {
                    source,
                    file_path: name,
                    shader_defs: defs.clone(),
                    shader_type: ShaderType::Wgsl,
                    ..Default::default()
                })
                .unwrap_or_else(|e| panic!("compose {name} (mask {mask:04b}): {e}"));
            Validator::new(ValidationFlags::all(), Capabilities::all())
                .validate(&module)
                .unwrap_or_else(|e| panic!("validate {name} (mask {mask:04b}): {e:?}"));
        }
    }
}

/// The IBL bake shaders compose + validate (no GPU), catching WGSL errors
/// in the env-cube / irradiance bakes at boot.
#[test]
fn composes_ibl_bake_pipelines() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    let mut inner = sys.inner.lock().unwrap();
    for name in [
        "khora::pipelines::ibl_sky",
        "khora::pipelines::ibl_irradiance",
        "khora::pipelines::ibl_prefilter",
        "khora::pipelines::ibl_brdf_lut",
        "khora::pipelines::skybox",
        "khora::pipelines::ibl_equirect",
    ] {
        let defs = inner.base_defs.clone();
        let source = pipeline_source(name);
        let module = inner
            .composer
            .make_naga_module(NagaModuleDescriptor {
                source,
                file_path: name,
                shader_defs: defs,
                shader_type: ShaderType::Wgsl,
                ..Default::default()
            })
            .unwrap_or_else(|e| panic!("compose {name}: {e}"));
        Validator::new(ValidationFlags::all(), Capabilities::all())
            .validate(&module)
            .unwrap_or_else(|e| panic!("validate {name}: {e:?}"));
    }
}

/// A dirty lib that `lit_forward` imports marks the lit pipeline as
/// affected; an unrelated dirty name does not.
#[test]
fn pipeline_dependency_tracking_is_transitive_and_precise() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    let inner = sys.inner.lock().unwrap();

    let dirty_material: HashSet<&str> = ["khora::std::material_textures"].into_iter().collect();
    assert!(
        pipeline_depends_on(&inner, "khora::pipelines::lit_forward", &dirty_material),
        "lit_forward imports material_textures so must be affected"
    );

    // The UI pipeline does not depend on the PBR material lib.
    let dirty_pbr_lib: HashSet<&str> = ["khora::lighting::attenuation"].into_iter().collect();
    assert!(
        !pipeline_depends_on(&inner, "khora::pipelines::ui", &dirty_pbr_lib),
        "ui must not depend on a lighting lib"
    );

    // A pipeline always depends on its own module name.
    let dirty_self: HashSet<&str> = ["khora::pipelines::ui"].into_iter().collect();
    assert!(pipeline_depends_on(
        &inner,
        "khora::pipelines::ui",
        &dirty_self
    ));
}

/// An overlaid lib registers again with the composer, and a pipeline importing it
/// still composes: the device-free half of `recompose_dirty`.
#[test]
fn overlay_lib_recomposes_and_dependent_pipeline_still_composes() {
    let sys = WgpuPipelineSystem::new().expect("system init");

    // A valid variant of the camera lib: original source plus a harmless
    // trailing comment, so the module is re-registered with new bytes.
    let original = LIB_MODULES
        .iter()
        .find(|(p, _)| *p == "khora::std::camera")
        .map(|(_, s)| *s)
        .expect("camera lib registered");
    let overlaid = format!("{original}\n// hot-reload overlay marker\n");

    sys.set_overlay_source("khora::std::camera", overlaid.clone());

    // Re-register the overlaid lib (no pipeline is cached, so no device is
    // used) and confirm a dependent pipeline composes against the new module.
    sys.recompose_dirty(&NoDevice)
        .expect("the overlaid lib recomposes");
    let mut inner = sys.inner.lock().unwrap();
    assert_eq!(
        inner.composed_libs.get("khora::std::camera"),
        Some(&overlaid),
        "the composer holds the overlaid lib"
    );
    let defs = inner.base_defs.clone();
    let lit = resolve_pipeline_source(&inner, "khora::pipelines::lit_forward").expect("lit source");
    inner
        .composer
        .make_naga_module(NagaModuleDescriptor {
            source: &lit,
            file_path: "khora::pipelines::lit_forward",
            shader_defs: defs,
            shader_type: ShaderType::Wgsl,
            ..Default::default()
        })
        .expect("lit_forward composes against the overlaid camera lib");
}

/// Returns the embedded source of the built-in lib `path`.
fn lib_source(path: &str) -> String {
    LIB_MODULES
        .iter()
        .find(|(p, _)| *p == path)
        .map(|(_, s)| (*s).to_owned())
        .unwrap_or_else(|| panic!("`{path}` is a built-in lib"))
}

/// Asserts that the composer holds every built-in lib module.
fn assert_every_lib_composed(sys: &WgpuPipelineSystem, context: &str) {
    let inner = sys.inner.lock().unwrap();
    for (lib, _) in LIB_MODULES {
        assert!(
            inner.composer.contains_module(lib),
            "{context}: the built-in `{lib}` is in the composer"
        );
    }
}

/// Composes `khora::pipelines::lit_forward` against the modules the composer
/// holds now.
fn compose_lit_forward(inner: &mut Inner) -> Result<naga::Module, String> {
    let defs = inner.base_defs.clone();
    let lit = resolve_pipeline_source(inner, "khora::pipelines::lit_forward")
        .expect("the lit pipeline has a source");
    inner
        .composer
        .make_naga_module(NagaModuleDescriptor {
            source: &lit,
            file_path: "khora::pipelines::lit_forward",
            shader_defs: defs,
            shader_type: ShaderType::Wgsl,
            ..Default::default()
        })
        .map_err(|e| e.to_string())
}

/// Clearing the overlays restores the engine's module.
///
/// An overlay of `khora::std::camera` without the `camera` binding breaks
/// `lit_forward`; cleared and recomposed, `lit_forward` composes from the
/// engine's source again.
#[test]
fn clear_overlays_restores_the_engines_module() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    let original = LIB_MODULES
        .iter()
        .find(|(p, _)| *p == "khora::std::camera")
        .map(|(_, s)| (*s).to_owned())
        .expect("camera lib registered");
    let overlay = "#define_import_path khora::std::camera\n\n\
                   fn khora_overlay_marker() -> f32 { return 1.0; }\n"
        .to_owned();

    sys.set_overlay_source("khora::std::camera", overlay.clone());
    sys.recompose_dirty(&NoDevice)
        .expect("the overlay recomposes");
    {
        let mut inner = sys.inner.lock().unwrap();
        assert_eq!(
            resolve_lib_source(&inner, "khora::std::camera").as_deref(),
            Some(overlay.as_str()),
            "the premise: the overlay is the camera lib's source"
        );
        assert!(
            compose_lit_forward(&mut inner).is_err(),
            "the premise: lit_forward does not compose against an overlay with no camera"
        );
    }

    sys.clear_overlays();

    {
        let inner = sys.inner.lock().unwrap();
        assert_eq!(
            resolve_lib_source(&inner, "khora::std::camera").as_deref(),
            Some(original.as_str()),
            "the camera lib's source is the engine's again"
        );
    }
    sys.recompose_dirty(&NoDevice)
        .expect("the cleared overlays recompose");
    let mut inner = sys.inner.lock().unwrap();
    assert_eq!(
        inner.composed_libs.get("khora::std::camera"),
        Some(&original),
        "the composer holds the engine's camera lib again"
    );
    compose_lit_forward(&mut inner)
        .expect("lit_forward composes from the engine's camera lib again");
}

/// Clearing the overlays restores a module whose last overlay failed to compose.
///
/// When the project's broken overlay fails, the composer keeps its first one;
/// cleared and recomposed (the project restricted or closed), the camera lib is
/// the engine's and `lit_forward` composes.
#[test]
fn clear_overlays_restores_a_module_whose_last_overlay_failed_to_compose() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    let no_camera = "#define_import_path khora::std::camera\n\n\
                     fn khora_overlay_marker() -> f32 { return 1.0; }\n"
        .to_owned();
    // Its `#define_import_path` line deleted by mistake: the composer cannot
    // name it.
    let broken = "fn khora_overlay_marker() -> f32 { return 2.0; }\n".to_owned();

    sys.set_overlay_source("khora::std::camera", no_camera.clone());
    sys.recompose_dirty(&NoDevice)
        .expect("the first overlay recomposes");
    sys.set_overlay_source("khora::std::camera", broken);
    sys.recompose_dirty(&NoDevice)
        .expect("a lib that fails to compose is logged, not returned");
    {
        let mut inner = sys.inner.lock().unwrap();
        assert_eq!(
            resolve_lib_source(&inner, "khora::std::camera"),
            Some(no_camera),
            "the premise: the broken overlay is set aside"
        );
        assert!(
            compose_lit_forward(&mut inner).is_err(),
            "the premise: the composer still holds the first overlay, with no camera"
        );
    }

    sys.clear_overlays();
    sys.recompose_dirty(&NoDevice)
        .expect("the cleared overlays recompose");

    let mut inner = sys.inner.lock().unwrap();
    compose_lit_forward(&mut inner).expect(
        "lit_forward composes from the engine's camera lib once the project's overlays are cleared",
    );
}

/// An overlay of a module the system does not register adds no lib.
///
/// The project's `khora::project::extra` declares an import path but is no
/// lib the engine registers: once recomposed, the composer does not hold it,
/// so no pipeline can import it.
#[test]
fn an_overlay_of_an_unregistered_module_adds_no_lib() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    sys.set_overlay_source(
        "khora::project::extra",
        "#define_import_path khora::project::extra\n\n\
         fn project_extra() -> f32 { return 3.0; }\n"
            .to_owned(),
    );
    sys.recompose_dirty(&NoDevice)
        .expect("an unregistered overlay recomposes nothing");

    assert!(
        !sys.inner
            .lock()
            .unwrap()
            .composer
            .contains_module("khora::project::extra"),
        "the composer holds no lib the system does not register"
    );
    assert_every_lib_composed(&sys, "after the unregistered overlay");
}

/// An overlay declaring another module's import path is refused.
///
/// The overlay of `khora::std::model` declares `khora::std::camera` without
/// the `camera` binding; recomposed, both libs are composed from the engine's
/// sources and `lit_forward` composes.
#[test]
fn an_overlay_declaring_another_modules_import_path_is_refused() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    sys.set_overlay_source(
        "khora::std::model",
        "#define_import_path khora::std::camera\n\n\
         fn khora_overlay_marker() -> f32 { return 1.0; }\n"
            .to_owned(),
    );
    sys.recompose_dirty(&NoDevice)
        .expect("a refused overlay is logged, not returned");

    assert_every_lib_composed(&sys, "after the refused overlay");
    let mut inner = sys.inner.lock().unwrap();
    assert_eq!(
        resolve_lib_source(&inner, "khora::std::model"),
        Some(lib_source("khora::std::model")),
        "the refused overlay is set aside"
    );
    compose_lit_forward(&mut inner)
        .expect("lit_forward composes from the engine's camera and model libs");
}

/// Clearing the overlays keeps every built-in module a project overlaid.
///
/// The project overlays `structs`, then `uniforms`, which imports `structs`.
/// Cleared and recomposed, every lib is in the composer whatever the hash
/// order (run twenty times).
#[test]
fn clear_overlays_keeps_every_builtin_module_a_project_overlaid() {
    for run in 0..20 {
        let sys = WgpuPipelineSystem::new().expect("system init");
        for lib in ["khora::lighting::structs", "khora::lighting::uniforms"] {
            sys.set_overlay_source(lib, format!("{}\n// overlay\n", lib_source(lib)));
            sys.recompose_dirty(&NoDevice)
                .unwrap_or_else(|e| panic!("run {run}: the overlaid `{lib}` recomposes: {e}"));
        }

        sys.clear_overlays();
        sys.recompose_dirty(&NoDevice)
            .expect("the cleared overlays recompose");

        assert_every_lib_composed(&sys, &format!("run {run}, after the clear"));
    }
}

/// A recomposed lib leaves the libs importing it composed.
///
/// `khora::shadow::bindings` is imported by `sample_2d` and `sample_cube`;
/// overlaid with its own source and recomposed, both stay in the composer and
/// `lit_forward`, which imports `sample_cube`, composes.
#[test]
fn a_recomposed_lib_leaves_the_libs_importing_it_composed() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    sys.set_overlay_source(
        "khora::shadow::bindings",
        format!("{}\n// overlay\n", lib_source("khora::shadow::bindings")),
    );
    sys.recompose_dirty(&NoDevice)
        .expect("the overlaid bindings recompose");

    assert_every_lib_composed(&sys, "after the bindings recomposed");
    compose_lit_forward(&mut sys.inner.lock().unwrap())
        .expect("lit_forward composes once the bindings it imports through sample_cube recompose");
}

/// A lib whose overlay fails to compose leaves every module composed.
///
/// In one pass, `structs` is overlaid with a source declaring no import path
/// and `bindings` with its own source. The broken overlay is set aside,
/// the composer keeps every lib, and `lit_forward` composes.
#[test]
fn a_lib_whose_overlay_fails_to_compose_leaves_every_module_composed() {
    for run in 0..20 {
        let sys = WgpuPipelineSystem::new().expect("system init");
        sys.set_overlay_source(
            "khora::lighting::structs",
            "fn khora_overlay_marker() -> f32 { return 2.0; }\n".to_owned(),
        );
        sys.set_overlay_source(
            "khora::shadow::bindings",
            format!("{}\n// overlay\n", lib_source("khora::shadow::bindings")),
        );
        sys.recompose_dirty(&NoDevice)
            .expect("a lib that fails to compose is logged, not returned");

        assert_every_lib_composed(&sys, &format!("run {run}"));
        let mut inner = sys.inner.lock().unwrap();
        assert_eq!(
            resolve_lib_source(&inner, "khora::lighting::structs"),
            Some(lib_source("khora::lighting::structs")),
            "run {run}: the broken overlay is set aside"
        );
        compose_lit_forward(&mut inner)
            .unwrap_or_else(|e| panic!("run {run}: lit_forward composes: {e}"));
    }
}

/// One hot-reload pass over the engine's own shader tree leaves `lit_forward`
/// composable.
///
/// A tool watching the engine's shader folder overlays, at its first pass,
/// every module with its own source, the test probe included. Recomposed,
/// every lib is in the composer and `lit_forward` composes, whatever the hash
/// order (run twenty times).
#[test]
fn a_pass_overlaying_the_whole_shader_tree_leaves_lit_forward_composable() {
    let probe = include_str!("../../shader/shaders/tests/spot_attenuation_probe.wgsl");
    for run in 0..20 {
        let sys = WgpuPipelineSystem::new().expect("system init");
        for (name, source) in LIB_MODULES.iter().chain(PIPELINE_MODULES) {
            sys.set_overlay_source(name, (*source).to_owned());
        }
        sys.set_overlay_source("khora::tests::spot_attenuation_probe", probe.to_owned());
        sys.recompose_dirty(&NoDevice)
            .unwrap_or_else(|e| panic!("run {run}: the pass recomposes: {e}"));

        assert_every_lib_composed(&sys, &format!("run {run}"));
        compose_lit_forward(&mut sys.inner.lock().unwrap())
            .unwrap_or_else(|e| panic!("run {run}: lit_forward composes: {e}"));
    }
}

/// The libs compose whatever their order: each is added after the libs it imports.
///
/// Listed in the reverse of the engine's order, every lib importing another
/// comes first, and every lib is still in the composer.
#[test]
fn compose_libs_adds_each_lib_after_its_imports_whatever_their_order() {
    let base_defs = WgpuPipelineSystem::new()
        .expect("system init")
        .inner
        .lock()
        .unwrap()
        .base_defs
        .clone();
    let reversed: Vec<(&str, &str)> = LIB_MODULES.iter().rev().copied().collect();

    let composer = libs::compose_libs(&reversed, &base_defs).expect("the libs compose");

    for (lib, _) in LIB_MODULES {
        assert!(
            composer.contains_module(lib),
            "the built-in `{lib}` is in the composer"
        );
    }
}

/// The system composes the libs and pipelines it registers, and nothing else.
///
/// The test probe, the egui shader and a project's own module are no modules
/// it composes.
#[test]
fn composes_its_registered_modules_only() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    for (name, _) in LIB_MODULES.iter().chain(PIPELINE_MODULES) {
        assert!(sys.composes(name), "`{name}` is a registered module");
    }
    for name in [
        "khora::tests::spot_attenuation_probe",
        "khora::standalone::egui",
        "khora::project::extra",
    ] {
        assert!(!sys.composes(name), "`{name}` is no registered module");
    }
}

/// A device `recompose_dirty` is handed while no pipeline is cached: it is
/// never asked to do anything.
#[derive(Debug)]
struct NoDevice;

impl GraphicsDevice for NoDevice {
    fn create_shader_module(
        &self,
        _d: &khora_core::renderer::api::shader::ShaderModuleDescriptor,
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
    ) -> Result<khora_core::renderer::api::pipeline::PipelineLayoutId, ResourceError> {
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
    fn create_bind_group(
        &self,
        _d: &khora_core::renderer::api::command::BindGroupDescriptor,
    ) -> Result<khora_core::renderer::api::command::BindGroupId, ResourceError> {
        unreachable!()
    }
    fn destroy_bind_group_layout(&self, _id: BindGroupLayoutId) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn destroy_bind_group(
        &self,
        _id: khora_core::renderer::api::command::BindGroupId,
    ) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn create_buffer(
        &self,
        _d: &khora_core::renderer::api::resource::BufferDescriptor,
    ) -> Result<khora_core::renderer::api::resource::BufferId, ResourceError> {
        unreachable!()
    }
    fn create_buffer_with_data(
        &self,
        _d: &khora_core::renderer::api::resource::BufferDescriptor,
        _data: &[u8],
    ) -> Result<khora_core::renderer::api::resource::BufferId, ResourceError> {
        unreachable!()
    }
    fn destroy_buffer(
        &self,
        _id: khora_core::renderer::api::resource::BufferId,
    ) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn write_buffer(
        &self,
        _id: khora_core::renderer::api::resource::BufferId,
        _offset: u64,
        _data: &[u8],
    ) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn write_buffer_async<'a>(
        &'a self,
        _id: khora_core::renderer::api::resource::BufferId,
        _offset: u64,
        _data: &'a [u8],
    ) -> Box<dyn std::future::Future<Output = Result<(), ResourceError>> + Send + 'static> {
        unreachable!()
    }
    fn create_texture(
        &self,
        _d: &khora_core::renderer::api::resource::TextureDescriptor,
    ) -> Result<khora_core::renderer::api::resource::TextureId, ResourceError> {
        unreachable!()
    }
    fn destroy_texture(
        &self,
        _id: khora_core::renderer::api::resource::TextureId,
    ) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn write_texture(
        &self,
        _id: khora_core::renderer::api::resource::TextureId,
        _data: &[u8],
        _bytes_per_row: Option<u32>,
        _offset: khora_core::math::dimension::Origin3D,
        _size: khora_core::math::dimension::Extent3D,
    ) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn create_texture_view(
        &self,
        _id: khora_core::renderer::api::resource::TextureId,
        _d: &khora_core::renderer::api::resource::TextureViewDescriptor,
    ) -> Result<khora_core::renderer::api::resource::TextureViewId, ResourceError> {
        unreachable!()
    }
    fn destroy_texture_view(
        &self,
        _id: khora_core::renderer::api::resource::TextureViewId,
    ) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn create_sampler(
        &self,
        _d: &khora_core::renderer::api::resource::SamplerDescriptor,
    ) -> Result<khora_core::renderer::api::resource::SamplerId, ResourceError> {
        unreachable!()
    }
    fn destroy_sampler(
        &self,
        _id: khora_core::renderer::api::resource::SamplerId,
    ) -> Result<(), ResourceError> {
        unreachable!()
    }
    fn create_command_encoder(
        &self,
        _label: Option<&str>,
    ) -> Box<dyn khora_core::renderer::traits::CommandEncoder> {
        unreachable!()
    }
    fn submit_command_buffer(
        &self,
        _command_buffer: khora_core::renderer::api::command::CommandBufferId,
    ) {
        unreachable!()
    }
    fn get_surface_format(&self) -> Option<khora_core::renderer::api::resource::TextureFormat> {
        unreachable!()
    }
    fn get_surface_size(&self) -> (u32, u32) {
        unreachable!()
    }
    fn get_adapter_info(&self) -> khora_core::renderer::api::device::GraphicsAdapterInfo {
        unreachable!()
    }
    fn supports_feature(&self, _feature_name: &str) -> bool {
        unreachable!()
    }
}

/// A pipeline of a [`PipelineLedger`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pipeline {
    Render(RenderPipelineId),
    Compute(ComputePipelineId),
}

/// What a [`PipelineLedger`] did to a pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Done {
    Created,
    Replaced,
    Destroyed,
}

/// A device numbering what it makes, and keeping what it did to each pipeline,
/// which shader modules it holds and what each layout binds.
///
/// A pipeline of a module it does not hold fails the test, and so does
/// destroying a module twice. It refuses to replace or destroy a pipeline it
/// does not hold.
#[derive(Debug, Default)]
struct PipelineLedger {
    made: AtomicUsize,
    modules: Mutex<HashSet<ShaderModuleId>>,
    /// The bind group layouts of each pipeline layout made, in order.
    layouts: Mutex<HashMap<PipelineLayoutId, Vec<BindGroupLayoutId>>>,
    /// The pipeline layout each compute pipeline was last built with.
    laid_out: Mutex<HashMap<ComputePipelineId, PipelineLayoutId>>,
    /// What was done to each pipeline, in order; a call refused is not here.
    done: Mutex<Vec<(Done, Pipeline)>>,
    refuse_pipelines: AtomicBool,
}

impl PipelineLedger {
    /// Returns an id no resource of this device has yet.
    fn next(&self) -> usize {
        self.made.fetch_add(1, Ordering::Relaxed)
    }

    /// Returns what was done to the pipelines so far, in order.
    fn done(&self) -> Vec<(Done, Pipeline)> {
        self.done.lock().unwrap().clone()
    }

    /// Returns whether it holds `pipeline`.
    fn holds(&self, pipeline: Pipeline) -> bool {
        let done = self.done.lock().unwrap();
        (done.iter().rev().find(|(_, of)| *of == pipeline))
            .is_some_and(|(done, _)| *done != Done::Destroyed)
    }

    /// Checks that it can build a pipeline of `module`.
    fn builds(&self, module: ShaderModuleId) -> Result<(), ResourceError> {
        assert!(
            self.modules.lock().unwrap().contains(&module),
            "a pipeline is built from {module:?}, which the device does not hold"
        );
        if self.refuse_pipelines.load(Ordering::Relaxed) {
            return Err(ResourceError::BackendError("refused".to_owned()));
        }
        Ok(())
    }

    /// Notes that `done` was done to `pipeline`, which it holds unless it was just created.
    fn note(&self, done: Done, pipeline: Pipeline) -> Result<(), ResourceError> {
        if done != Done::Created && !self.holds(pipeline) {
            return Err(ResourceError::NotFound);
        }
        self.done.lock().unwrap().push((done, pipeline));
        Ok(())
    }

    /// Keeps the layout the compute pipeline `id` is built with.
    fn lay_out(&self, id: ComputePipelineId, d: &ComputePipelineDescriptor) {
        let layout = d.layout.expect("a pipeline system names every layout");
        self.laid_out.lock().unwrap().insert(id, layout);
    }

    /// Returns how many shader modules it holds.
    fn modules_held(&self) -> usize {
        self.modules.lock().unwrap().len()
    }

    /// Returns how many pipeline layouts it has made.
    fn layouts_made(&self) -> usize {
        self.layouts.lock().unwrap().len()
    }

    /// Returns the bind group layouts the compute pipeline `id` was built with.
    fn groups_of(&self, id: ComputePipelineId) -> Vec<BindGroupLayoutId> {
        let layout = self.laid_out.lock().unwrap()[&id];
        self.layouts.lock().unwrap()[&layout].clone()
    }
}

impl GraphicsDevice for PipelineLedger {
    fn create_shader_module(
        &self,
        _d: &khora_core::renderer::api::shader::ShaderModuleDescriptor,
    ) -> Result<ShaderModuleId, ResourceError> {
        let id = ShaderModuleId(self.next());
        self.modules.lock().unwrap().insert(id);
        Ok(id)
    }
    fn destroy_shader_module(&self, id: ShaderModuleId) -> Result<(), ResourceError> {
        assert!(self.modules.lock().unwrap().remove(&id), "{id:?} not held");
        Ok(())
    }
    fn create_render_pipeline(
        &self,
        d: &RenderPipelineDescriptor,
    ) -> Result<RenderPipelineId, ResourceError> {
        self.builds(d.vertex_shader_module)?;
        let id = RenderPipelineId(self.next());
        self.note(Done::Created, Pipeline::Render(id))?;
        Ok(id)
    }
    fn replace_render_pipeline(
        &self,
        id: RenderPipelineId,
        d: &RenderPipelineDescriptor,
    ) -> Result<(), ResourceError> {
        self.builds(d.vertex_shader_module)?;
        self.note(Done::Replaced, Pipeline::Render(id))
    }
    fn create_pipeline_layout(
        &self,
        d: &PipelineLayoutDescriptor,
    ) -> Result<PipelineLayoutId, ResourceError> {
        let id = PipelineLayoutId(self.next());
        let groups = d.bind_group_layouts.to_vec();
        self.layouts.lock().unwrap().insert(id, groups);
        Ok(id)
    }
    fn destroy_render_pipeline(&self, id: RenderPipelineId) -> Result<(), ResourceError> {
        self.note(Done::Destroyed, Pipeline::Render(id))
    }
    fn create_compute_pipeline(
        &self,
        d: &ComputePipelineDescriptor,
    ) -> Result<ComputePipelineId, ResourceError> {
        self.builds(d.shader_module)?;
        let id = ComputePipelineId(self.next() as u64);
        self.note(Done::Created, Pipeline::Compute(id))?;
        self.lay_out(id, d);
        Ok(id)
    }
    fn replace_compute_pipeline(
        &self,
        id: ComputePipelineId,
        d: &ComputePipelineDescriptor,
    ) -> Result<(), ResourceError> {
        self.builds(d.shader_module)?;
        self.note(Done::Replaced, Pipeline::Compute(id))?;
        self.lay_out(id, d);
        Ok(())
    }
    fn destroy_compute_pipeline(&self, id: ComputePipelineId) -> Result<(), ResourceError> {
        self.note(Done::Destroyed, Pipeline::Compute(id))
    }
    fn create_bind_group_layout(
        &self,
        _d: &BindGroupLayoutDescriptor,
    ) -> Result<BindGroupLayoutId, ResourceError> {
        Ok(BindGroupLayoutId(self.next()))
    }
    fn create_bind_group(
        &self,
        _d: &khora_core::renderer::api::command::BindGroupDescriptor,
    ) -> Result<khora_core::renderer::api::command::BindGroupId, ResourceError> {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn destroy_bind_group_layout(&self, _id: BindGroupLayoutId) -> Result<(), ResourceError> {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn destroy_bind_group(
        &self,
        _id: khora_core::renderer::api::command::BindGroupId,
    ) -> Result<(), ResourceError> {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn create_buffer(
        &self,
        _d: &khora_core::renderer::api::resource::BufferDescriptor,
    ) -> Result<khora_core::renderer::api::resource::BufferId, ResourceError> {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn create_buffer_with_data(
        &self,
        _d: &khora_core::renderer::api::resource::BufferDescriptor,
        _data: &[u8],
    ) -> Result<khora_core::renderer::api::resource::BufferId, ResourceError> {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn destroy_buffer(
        &self,
        _id: khora_core::renderer::api::resource::BufferId,
    ) -> Result<(), ResourceError> {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn write_buffer(
        &self,
        _id: khora_core::renderer::api::resource::BufferId,
        _offset: u64,
        _data: &[u8],
    ) -> Result<(), ResourceError> {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn write_buffer_async<'a>(
        &'a self,
        _id: khora_core::renderer::api::resource::BufferId,
        _offset: u64,
        _data: &'a [u8],
    ) -> Box<dyn std::future::Future<Output = Result<(), ResourceError>> + Send + 'static> {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn create_texture(
        &self,
        _d: &khora_core::renderer::api::resource::TextureDescriptor,
    ) -> Result<khora_core::renderer::api::resource::TextureId, ResourceError> {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn destroy_texture(
        &self,
        _id: khora_core::renderer::api::resource::TextureId,
    ) -> Result<(), ResourceError> {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn write_texture(
        &self,
        _id: khora_core::renderer::api::resource::TextureId,
        _data: &[u8],
        _bytes_per_row: Option<u32>,
        _offset: khora_core::math::dimension::Origin3D,
        _size: khora_core::math::dimension::Extent3D,
    ) -> Result<(), ResourceError> {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn create_texture_view(
        &self,
        _id: khora_core::renderer::api::resource::TextureId,
        _d: &khora_core::renderer::api::resource::TextureViewDescriptor,
    ) -> Result<khora_core::renderer::api::resource::TextureViewId, ResourceError> {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn destroy_texture_view(
        &self,
        _id: khora_core::renderer::api::resource::TextureViewId,
    ) -> Result<(), ResourceError> {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn create_sampler(
        &self,
        _d: &khora_core::renderer::api::resource::SamplerDescriptor,
    ) -> Result<khora_core::renderer::api::resource::SamplerId, ResourceError> {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn destroy_sampler(
        &self,
        _id: khora_core::renderer::api::resource::SamplerId,
    ) -> Result<(), ResourceError> {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn create_command_encoder(
        &self,
        _label: Option<&str>,
    ) -> Box<dyn khora_core::renderer::traits::CommandEncoder> {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn submit_command_buffer(
        &self,
        _command_buffer: khora_core::renderer::api::command::CommandBufferId,
    ) {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn get_surface_format(&self) -> Option<khora_core::renderer::api::resource::TextureFormat> {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn get_surface_size(&self) -> (u32, u32) {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn get_adapter_info(&self) -> khora_core::renderer::api::device::GraphicsAdapterInfo {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
    fn supports_feature(&self, _feature_name: &str) -> bool {
        unreachable!("a pipeline system makes shader modules, layouts and pipelines only")
    }
}

const CULLING: &str = "khora::pipelines::light_culling";

/// Returns the light culling pipeline's spec at `entry_point`, binding `layouts`.
fn culling(entry_point: &'static str, layouts: &[LayoutKey]) -> ComputePipelineSpec {
    ComputePipelineSpec {
        label: "light culling",
        shader: CULLING,
        variant: ShaderVariantKey::empty(),
        bind_group_layouts: layouts.iter().copied().map(LayoutSpec::Named).collect(),
        entry_point,
    }
}

const UNLIT: &str = "khora::pipelines::unlit";

/// Returns a spec of the unlit pipeline, with `fs_entry` as its fragment stage.
fn unlit(fs_entry: Option<&'static str>) -> PipelineSpec {
    PipelineSpec {
        label: "unlit",
        shader: UNLIT,
        variant: ShaderVariantKey::empty(),
        bind_group_layouts: [LayoutKey::Camera, LayoutKey::Model, LayoutKey::Material]
            .map(LayoutSpec::Named)
            .to_vec(),
        vertex_buffers: Vec::new(),
        vs_entry: "vs_main",
        fs_entry,
        primitive: PrimitiveStateDescriptor::default(),
        depth_stencil: None,
        color_targets: Vec::new(),
        multisample: MultisampleStateDescriptor {
            count: SampleCount::X1,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
    }
}

/// Returns `source` with a comment that tells `edition` apart.
fn edition_of(source: &str, edition: &str) -> String {
    format!("{source}\n// {edition}\n")
}

/// Returns the light culling source with a comment that tells `edition` apart.
fn culling_edition(edition: &str) -> String {
    edition_of(pipeline_source(CULLING), edition)
}

/// Lays `source` over the shader module `name` and rebuilds what it changed.
fn edit(sys: &WgpuPipelineSystem, device: &PipelineLedger, name: &str, source: String) {
    sys.set_overlay_source(name, source);
    sys.recompose_dirty(device)
        .expect("a rebuild that fails is logged, not returned");
}

/// Lays `source` over the light culling shader and rebuilds what it changed.
fn edit_culling(sys: &WgpuPipelineSystem, device: &PipelineLedger, source: String) {
    edit(sys, device, CULLING, source);
}

/// Asserts that `device` replaced each of `pipelines` once since it had done
/// `before` things, and did nothing else to any pipeline.
fn assert_each_replaced(
    device: &PipelineLedger,
    before: usize,
    pipelines: &[Pipeline],
    when: &str,
) {
    let done = &device.done()[before..];
    assert_eq!(done.len(), pipelines.len(), "{when}: {done:?}");
    for pipeline in pipelines {
        let replaced = (Done::Replaced, *pipeline);
        assert!(done.contains(&replaced), "{when}: {done:?}");
    }
}

/// A render pipeline rebuilt from an edited shader keeps the id it was served
/// under: a lane holds it from frame to frame, and draws with it.
///
/// So it does when the lib its shader imports is edited, and when the engine's
/// own sources come back. Two pipelines of one shader each keep their own.
#[test]
fn a_rebuilt_render_pipeline_keeps_its_id() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    let device = PipelineLedger::default();
    let specs = [unlit(Some("fs_main")), unlit(None)];
    let served = || {
        specs.each_ref().map(|spec| {
            sys.pipeline(&device, spec)
                .expect("the unlit pipeline is served")
        })
    };
    let ids = served();
    let pipelines = ids.map(Pipeline::Render);
    assert_eq!(device.done(), pipelines.map(|made| (Done::Created, made)));

    let camera = "khora::std::camera";
    for (name, source, when) in [
        (UNLIT, edition_of(pipeline_source(UNLIT), "first"), "first"),
        (
            UNLIT,
            edition_of(pipeline_source(UNLIT), "second"),
            "second",
        ),
        (camera, edition_of(&lib_source(camera), "lib"), "lib"),
    ] {
        let before = device.done().len();
        edit(&sys, &device, name, source);
        assert_eq!(served(), ids, "after the {when} edit");
        assert_each_replaced(&device, before, &pipelines, when);
    }

    let before = device.done().len();
    sys.clear_overlays();
    sys.recompose_dirty(&device).expect("the engine's again");
    assert_eq!(served(), ids, "once the overlays are dropped");
    assert_each_replaced(&device, before, &pipelines, "overlays dropped");
}

/// A compute pipeline rebuilt from an edited shader keeps the id it was served
/// under: a lane holds it from frame to frame, and dispatches with it.
///
/// So it does when the engine's own source comes back. Two pipelines of one
/// shader each keep their own.
#[test]
fn a_rebuilt_compute_pipeline_keeps_its_id() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    let device = PipelineLedger::default();
    let specs = [culling("cs_main", &[]), culling("cs_other", &[])];
    let served = || {
        specs.each_ref().map(|spec| {
            sys.compute_pipeline(&device, spec)
                .expect("the culling pipeline is served")
        })
    };
    let ids = served();
    let pipelines = ids.map(Pipeline::Compute);
    assert_eq!(device.done(), pipelines.map(|made| (Done::Created, made)));

    for edition in ["first", "second", "third"] {
        let before = device.done().len();
        edit_culling(&sys, &device, culling_edition(edition));
        assert_eq!(served(), ids, "after the {edition} edit");
        assert_each_replaced(&device, before, &pipelines, edition);
    }

    let before = device.done().len();
    sys.clear_overlays();
    sys.recompose_dirty(&device).expect("the engine's again");
    assert_eq!(served(), ids, "once the overlays are dropped");
    assert_each_replaced(&device, before, &pipelines, "overlays dropped");
}

/// An edit that does not compose, or whose pipeline the device refuses, leaves
/// the last pipeline built in place under its id; the next edit that builds
/// replaces it there.
#[test]
fn a_rebuild_that_fails_keeps_the_pipeline_until_an_edit_builds() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    let device = PipelineLedger::default();
    let served = || {
        let render = sys
            .pipeline(&device, &unlit(Some("fs_main")))
            .expect("the unlit pipeline is served");
        let compute = sys
            .compute_pipeline(&device, &culling("cs_main", &[]))
            .expect("the culling pipeline is served");
        [Pipeline::Render(render), Pipeline::Compute(compute)]
    };
    let ids = served();

    for (name, pipeline) in [(UNLIT, ids[0]), (CULLING, ids[1])] {
        let edition = |edition: &str| edition_of(pipeline_source(name), edition);
        let before = device.done().len();

        edit(&sys, &device, name, "fn half_typed(".to_owned());
        assert_eq!(served(), ids, "`{name}`: an edit that does not compose");

        device.refuse_pipelines.store(true, Ordering::Relaxed);
        edit(&sys, &device, name, edition("refused"));
        assert_eq!(served(), ids, "`{name}`: a pipeline the device refuses");
        assert_each_replaced(&device, before, &[], name);

        device.refuse_pipelines.store(false, Ordering::Relaxed);
        edit(&sys, &device, name, edition("fixed"));
        assert_eq!(served(), ids, "`{name}`: the edit that builds again");
        assert_each_replaced(&device, before, &[pipeline], name);
    }
}

const CAMERA: &str = "khora::std::camera";
const ATTENUATION: &str = "khora::lighting::attenuation";
const BINDINGS: &str = "khora::shadow::bindings";
const SAMPLE_2D: &str = "khora::shadow::sample_2d";

/// A lib, another one it can be edited to call, and the source of a shader
/// importing the first alone.
struct LibPair {
    lib: &'static str,
    needed: &'static str,
    shader: String,
}

impl LibPair {
    /// Returns a pair whose needed lib comes first in the engine's order, then
    /// one whose needed lib comes after and which its engine source does not import.
    fn each() -> [Self; 2] {
        [
            Self {
                lib: SAMPLE_2D,
                needed: BINDINGS,
                shader: shadowed_source(),
            },
            Self {
                lib: CAMERA,
                needed: ATTENUATION,
                shader: pipeline_source(UNLIT).to_owned(),
            },
        ]
    }

    /// Returns the lib's source, calling a function its needed lib lacks.
    fn calling(&self) -> String {
        format!(
            "{}\n#import {}::khora_added\nfn khora_calls() -> f32 {{ return khora_added(); }}\n",
            lib_source(self.lib),
            self.needed
        )
    }

    /// Returns the needed lib's source with that function.
    fn providing(&self) -> String {
        format!(
            "{}\nfn khora_added() -> f32 {{ return 1.0; }}\n",
            lib_source(self.needed)
        )
    }

    /// Returns a system and its device, serving a pipeline of the pair's shader.
    fn served(&self) -> (WgpuPipelineSystem, PipelineLedger, Pipeline) {
        let sys = WgpuPipelineSystem::new().expect("system init");
        let device = PipelineLedger::default();
        edit(&sys, &device, UNLIT, self.shader.clone());
        let id = sys
            .pipeline(&device, &unlit(Some("fs_main")))
            .expect("the pair's pipeline is served");
        (sys, device, Pipeline::Render(id))
    }
}

/// Returns a shader that imports the 2D shadow sampling and no other lib.
fn shadowed_source() -> String {
    format!(
        "#import {SAMPLE_2D}::sample_shadow_pcf
@vertex fn vs_main() -> @builtin(position) vec4<f32> {{ return vec4<f32>(); }}
@fragment fn fs_main() -> @location(0) vec4<f32> {{
    return vec4<f32>(sample_shadow_pcf(mat4x4<f32>(), vec3<f32>(), vec3<f32>(), 0, 0.0, 0.0));
}}"
    )
}

/// Asserts that `source` is what the composer holds `lib` from, and the source
/// the system gives for it; a failure shows their last lines.
fn assert_held(sys: &WgpuPipelineSystem, lib: &str, source: &str, when: &str) {
    let inner = sys.inner.lock().unwrap();
    let held = inner.composed_libs.get(lib).cloned();
    for (what, got) in [("held", held), ("read", resolve_lib_source(&inner, lib))] {
        let got = got.unwrap_or_else(|| panic!("{when}: `{lib}` is not {what}"));
        assert!(
            got == source,
            "{when}: `{lib}` is {what} from a source ending with {:?}, not {:?}",
            got.lines().last(),
            source.lines().last()
        );
    }
}

/// Asserts that the camera lib, edited to end with `broken`, is set aside.
///
/// The last source that composed stays, the engine's then an earlier edit's;
/// no pipeline is rebuilt, and shaders importing the lib still compose, one
/// built afterwards and one edited afterwards.
fn assert_set_aside(broken: &str) {
    let sys = WgpuPipelineSystem::new().expect("system init");
    let device = PipelineLedger::default();
    let id = sys
        .pipeline(&device, &unlit(Some("fs_main")))
        .expect("the unlit pipeline is served");
    let pipeline = Pipeline::Render(id);
    let engine = lib_source(CAMERA);
    let mended = edition_of(&engine, "mended");
    let assert_kept = |source: &str, when: &str| {
        let when = format!("`{broken}`, {when}");
        let before = device.done().len();
        edit(&sys, &device, CAMERA, format!("{source}\n{broken}\n"));
        assert_held(&sys, CAMERA, source, &when);
        assert_each_replaced(&device, before, &[], &when);
        assert_eq!(device.modules_held(), 1, "{when}: no module is dropped");
        compose_lit_forward(&mut sys.inner.lock().unwrap())
            .unwrap_or_else(|e| panic!("{when}: lit_forward composes: {e}"));
    };

    assert_kept(&engine, "over the engine's");

    let before = device.done().len();
    edit(&sys, &device, CAMERA, mended.clone());
    assert_held(&sys, CAMERA, &mended, "mended");
    assert_each_replaced(&device, before, &[pipeline], "mended");

    assert_kept(&mended, "over an earlier edit");

    let before = device.done().len();
    let edited = edition_of(pipeline_source(UNLIT), "edited");
    edit(&sys, &device, UNLIT, edited);
    assert_each_replaced(&device, before, &[pipeline], "a shader edited afterwards");
}

/// A lib overlay with a syntax error is set aside.
#[test]
fn a_lib_overlay_with_a_syntax_error_is_set_aside() {
    assert_set_aside("fn half_typed(");
}

/// A lib overlay with an error its syntax does not show is set aside, the error
/// in a function's body included.
///
/// In turn: a call to an unknown function, a value of the wrong type returned,
/// an operator between types that have none, and a struct member the composer
/// cannot name, which fails only the shaders importing the lib.
#[test]
fn a_lib_overlay_with_an_error_its_syntax_does_not_show_is_set_aside() {
    for broken in [
        "fn khora_broken() -> f32 { return khora_unknown(); }",
        "fn khora_broken() -> f32 { return vec3<f32>(); }",
        "fn khora_broken(a: i32, b: f32) -> f32 { return b + a; }",
        "struct KhoraBroken { member1: f32 }\n\
         fn khora_broken(k: KhoraBroken) -> f32 { return k.member1; }",
    ] {
        assert_set_aside(broken);
    }
}

/// A lib set aside for want of what another lib lacks is taken once that one
/// is edited, and the pipelines importing it are rebuilt.
#[test]
fn a_lib_set_aside_is_taken_once_the_lib_it_needs_is_edited() {
    for pair in LibPair::each() {
        let (sys, device, pipeline) = pair.served();

        let before = device.done().len();
        edit(&sys, &device, pair.lib, pair.calling());
        assert_held(&sys, pair.lib, &lib_source(pair.lib), "set aside");
        assert_each_replaced(&device, before, &[], "set aside");

        edit(&sys, &device, pair.needed, pair.providing());
        assert_held(&sys, pair.needed, &pair.providing(), "the lib needed");
        assert_held(&sys, pair.lib, &pair.calling(), "taken");
        assert_each_replaced(&device, before, &[pipeline], "taken");
    }
}

/// Two libs edited together, one calling what the other gains, are both taken
/// whatever the order they are edited in, and a pipeline is rebuilt once.
#[test]
fn two_libs_edited_together_are_taken_whatever_their_order() {
    for pair in LibPair::each() {
        let edits = [(pair.lib, pair.calling()), (pair.needed, pair.providing())];
        for order in [[0, 1], [1, 0]] {
            let (sys, device, pipeline) = pair.served();
            let before = device.done().len();
            for (lib, source) in order.map(|edit| edits[edit].clone()) {
                sys.set_overlay_source(lib, source);
            }
            sys.recompose_dirty(&device).expect("the libs recompose");

            for (lib, source) in &edits {
                assert_held(&sys, lib, source, &format!("in order {order:?}"));
            }
            assert_each_replaced(&device, before, &[pipeline], pair.lib);
        }
    }
}

/// A lib set aside changes nothing its shaders depend on: editing a lib only
/// its set aside source imports rebuilds no pipeline.
#[test]
fn a_lib_set_aside_brings_none_of_its_imports() {
    let [_, pair] = LibPair::each();
    let (sys, device, _) = pair.served();
    let before = device.done().len();
    edit(&sys, &device, pair.lib, pair.calling());

    let unrelated = edition_of(&lib_source(pair.needed), "without the function");
    edit(&sys, &device, pair.needed, unrelated.clone());

    assert_held(&sys, pair.needed, &unrelated, "the lib edited");
    assert_held(&sys, pair.lib, &lib_source(pair.lib), "set aside");
    assert_each_replaced(&device, before, &[], "no lib it imports was edited");
}

/// A lib set aside is forgotten once the overlays are cleared: the lib it
/// needed, edited later, does not bring it back.
#[test]
fn a_lib_set_aside_is_forgotten_when_the_overlays_are_cleared() {
    for pair in LibPair::each() {
        let (sys, device, _) = pair.served();
        edit(&sys, &device, pair.lib, pair.calling());

        sys.clear_overlays();
        edit(&sys, &device, pair.needed, pair.providing());

        assert_held(&sys, pair.needed, &pair.providing(), "the lib needed");
        assert_held(&sys, pair.lib, &lib_source(pair.lib), "cleared");
    }
}

/// A lib set aside is forgotten once it is edited again, to a new source or
/// back to the one held: the lib it needed, edited later, does not bring it back.
#[test]
fn a_lib_set_aside_is_forgotten_when_it_is_edited_again() {
    for pair in LibPair::each() {
        let engine = lib_source(pair.lib);
        for newer in [edition_of(&engine, "newer"), engine] {
            let (sys, device, _) = pair.served();
            edit(&sys, &device, pair.lib, pair.calling());

            edit(&sys, &device, pair.lib, newer.clone());
            assert_held(&sys, pair.lib, &newer, "edited again");
            edit(&sys, &device, pair.needed, pair.providing());

            assert_held(&sys, pair.needed, &pair.providing(), "the lib needed");
            assert_held(&sys, pair.lib, &newer, "once the other is edited");
        }
    }
}

/// Every lib of the engine compiles on its own: overlaid with its source and a
/// comment, it is taken.
#[test]
fn every_engine_lib_compiles_on_its_own() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    for (lib, source) in LIB_MODULES {
        let edited = edition_of(source, "edited");
        sys.set_overlay_source(lib, edited.clone());
        sys.recompose_dirty(&NoDevice).expect("the lib recomposes");
        assert_held(&sys, lib, &edited, "edited");
    }
    compose_lit_forward(&mut sys.inner.lock().unwrap()).expect("lit_forward composes");
}

/// An edit that breaks the libs importing it is taken: only the lib edited is
/// checked, so a name used by two libs is changed one file at a time.
///
/// The pipeline stays as it is until the lib importing the name follows.
#[test]
fn an_edit_that_breaks_the_libs_importing_it_is_taken() {
    let [pair, _] = LibPair::each();
    let (sys, device, pipeline) = pair.served();
    let renamed = |lib: &str| lib_source(lib).replace("shadow_sampler", "shadow_compare");

    let before = device.done().len();
    edit(&sys, &device, pair.needed, renamed(pair.needed));
    assert_held(&sys, pair.needed, &renamed(pair.needed), "renamed");
    assert_held(&sys, pair.lib, &lib_source(pair.lib), "yet to follow");
    assert_each_replaced(&device, before, &[], "yet to follow");

    edit(&sys, &device, pair.lib, renamed(pair.lib));
    assert_held(&sys, pair.lib, &renamed(pair.lib), "following");
    assert_each_replaced(&device, before, &[pipeline], "following");
}

/// A lib giving one binding to two variables is taken: only a shader using both
/// is wrong, and one using either composes.
#[test]
fn a_lib_giving_one_binding_to_two_variables_is_taken() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    let device = PipelineLedger::default();
    // The cube atlas moves onto the 2D one's binding.
    let shared = lib_source(BINDINGS).replace("@binding(3)", "@binding(1)");
    assert_eq!(shared.matches("@binding(1)").count(), 2, "the premise");

    edit(&sys, &device, BINDINGS, shared.clone());
    assert_held(&sys, BINDINGS, &shared, "one binding, two variables");

    edit(&sys, &device, UNLIT, shadowed_source());
    sys.pipeline(&device, &unlit(Some("fs_main")))
        .expect("a shader using the 2D atlas alone composes");
}

/// A lib overlay the composer panics on is set aside like any that does not
/// compose, and the system still serves pipelines.
///
/// `naga_oil` panics on an override constant computed from another, and on one
/// sizing an array. No pipeline served here imports the lib.
#[test]
fn a_lib_overlay_the_composer_panics_on_is_set_aside() {
    for constants in [
        "override KHORA_SIDE: u32 = 4u;\noverride KHORA_AREA: u32 = KHORA_SIDE * 4u;",
        "override KHORA_SIDE: u32 = 4u;\nvar<workgroup> khora_row: array<u32, KHORA_SIDE>;",
    ] {
        let sys = WgpuPipelineSystem::new().expect("system init");
        let device = PipelineLedger::default();
        let engine = lib_source(SAMPLE_2D);

        edit(&sys, &device, SAMPLE_2D, format!("{engine}\n{constants}\n"));

        assert_held(&sys, SAMPLE_2D, &engine, constants);
        sys.pipeline(&device, &unlit(Some("fs_main")))
            .expect("a pipeline is served afterwards");
    }
}

/// A pipeline overlay `naga` panics on fails like any that does not compose:
/// its pipeline stays, and the system goes on.
///
/// The panic comes from an override constant computed from another, once the
/// shader reads it. One sizing an array panics in a lib only: here it is an
/// ordinary error. Afterwards another pipeline is built, an edited lib is
/// taken, and the next edit that composes rebuilds the pipeline.
#[test]
fn a_pipeline_overlay_the_composer_panics_on_keeps_its_pipeline() {
    for (constants, read) in [
        (
            "override KHORA_SIDE: u32 = 4u;\noverride KHORA_AREA: u32 = KHORA_SIDE * 4u;",
            "KHORA_AREA",
        ),
        (
            "override KHORA_SIDE: u32 = 4u;\nvar<workgroup> khora_row: array<u32, KHORA_SIDE>;",
            "khora_row[0]",
        ),
    ] {
        let sys = WgpuPipelineSystem::new().expect("system init");
        let device = PipelineLedger::default();
        let served = || {
            sys.pipeline(&device, &unlit(Some("fs_main")))
                .expect("the unlit pipeline is served")
        };
        let id = served();
        let before = device.done().len();

        let overlay = format!(
            "{constants}
@vertex fn vs_main() -> @builtin(position) vec4<f32> {{ return vec4<f32>(); }}
@fragment fn fs_main() -> @location(0) vec4<f32> {{ return vec4<f32>(f32({read})); }}"
        );
        edit(&sys, &device, UNLIT, overlay);
        assert_eq!(served(), id, "{constants}");
        assert_each_replaced(&device, before, &[], constants);

        sys.compute_pipeline(&device, &culling("cs_main", &[]))
            .expect("another pipeline is built afterwards");
        let lib = edition_of(&lib_source(SAMPLE_2D), "edited");
        edit(&sys, &device, SAMPLE_2D, lib.clone());
        assert_held(&sys, SAMPLE_2D, &lib, constants);

        let before = device.done().len();
        let mended = edition_of(pipeline_source(UNLIT), "mended");
        edit(&sys, &device, UNLIT, mended);
        assert_eq!(served(), id, "{constants}, mended");
        assert_each_replaced(&device, before, &[Pipeline::Render(id)], "mended");
    }
}

/// Libs edited together, each calling the one after it in the engine's order,
/// are all taken in one recompose, however long the chain.
#[test]
fn a_chain_of_libs_edited_together_is_taken_in_one_recompose() {
    let chain = [CAMERA, "khora::std::model", ATTENUATION, BINDINGS];
    let edited = |link: usize| {
        let calls = chain.get(link + 1).map_or(String::new(), |next| {
            let called = link + 1;
            format!("#import {next}::link_{called}_\nfn calls() -> f32 {{ return link_{called}_(); }}\n")
        });
        let own = format!("fn link_{link}_() -> f32 {{ return 1.0; }}");
        format!("{}\n{own}\n{calls}", lib_source(chain[link]))
    };
    let sys = WgpuPipelineSystem::new().expect("system init");
    for (link, lib) in chain.iter().enumerate() {
        sys.set_overlay_source(lib, edited(link));
    }

    sys.recompose_dirty(&NoDevice).expect("the libs recompose");

    for (link, lib) in chain.iter().enumerate() {
        assert_held(&sys, lib, &edited(link), "edited together");
    }
}

/// A lib whose overlay is deleted from the project goes back to the engine's,
/// and the one calling what it gained is set aside until it comes back.
///
/// A deletion clears the overlays and sets those left again.
#[test]
fn a_lib_calling_a_deleted_overlay_is_set_aside_until_it_comes_back() {
    for pair in LibPair::each() {
        let (sys, device, pipeline) = pair.served();
        sys.set_overlay_source(pair.needed, pair.providing());
        edit(&sys, &device, pair.lib, pair.calling());
        assert_held(&sys, pair.lib, &pair.calling(), "both edited");

        let before = device.done().len();
        sys.clear_overlays();
        sys.set_overlay_source(UNLIT, pair.shader.clone());
        edit(&sys, &device, pair.lib, pair.calling());
        assert_held(&sys, pair.needed, &lib_source(pair.needed), "deleted");
        assert_held(&sys, pair.lib, &lib_source(pair.lib), "set aside");
        assert_each_replaced(&device, before, &[pipeline], "deleted");

        let before = device.done().len();
        edit(&sys, &device, pair.needed, pair.providing());
        assert_held(&sys, pair.lib, &pair.calling(), "back");
        assert_each_replaced(&device, before, &[pipeline], "back");
    }
}

/// Returns a shader whose vertex stage returns `position`, after `head`.
fn shader_reading(head: &str, position: &str) -> String {
    format!(
        "{head}
@vertex fn vs_main() -> @builtin(position) vec4<f32> {{ return {position}; }}
@fragment fn fs_main() -> @location(0) vec4<f32> {{ return vec4<f32>(); }}
"
    )
}

/// Returns how many times an edit of the lib `lib` replaces the unlit pipeline,
/// its shader and libs coming from `overlays`.
///
/// Fails when the edit does anything else to a pipeline, or is not taken.
fn replacements_by_edit_of(lib: &str, overlays: &[(&str, &str)], when: &str) -> usize {
    let sys = WgpuPipelineSystem::new().expect("system init");
    let device = PipelineLedger::default();
    for (name, source) in overlays {
        edit(&sys, &device, name, (*source).to_owned());
    }
    let id = sys
        .pipeline(&device, &unlit(Some("fs_main")))
        .unwrap_or_else(|e| panic!("{when}: the shader builds: {e}"));

    let before = device.done().len();
    let edited = edition_of(&lib_source(lib), "edited");
    edit(&sys, &device, lib, edited.clone());
    assert_held(&sys, lib, &edited, when);
    let done = device.done()[before..].to_vec();
    let replaced = (Done::Replaced, Pipeline::Render(id));
    assert!(done.iter().all(|did| *did == replaced), "{when}: {done:?}");
    done.len()
}

/// A pipeline is replaced once when a lib it uses is edited, whatever form names
/// that lib in its shader.
#[test]
fn a_pipeline_is_rebuilt_when_a_lib_it_uses_changes_however_it_imports_it() {
    let forms = [
        (
            "one item",
            "#import khora::std::camera::camera",
            "camera.camera_position",
        ),
        (
            "an item under another name",
            "#import khora::std::camera::camera as view",
            "view.camera_position",
        ),
        (
            "a module",
            "#import khora::std::camera",
            "camera::camera.camera_position",
        ),
        (
            "a module under another name",
            "#import khora::std::camera as view",
            "view::camera.camera_position",
        ),
        (
            "an item list",
            "#import khora::std::camera::{CameraUniforms, camera}",
            "camera.camera_position",
        ),
        (
            "several items on a line",
            "#import khora::std::model::model, khora::std::camera::camera",
            "model.model_matrix * camera.camera_position",
        ),
        (
            "a group",
            "#import khora::std::{model::model, camera::camera}",
            "model.model_matrix * camera.camera_position",
        ),
        (
            "nested groups",
            "#import khora::{lighting::structs::PointLight, std::{model::model, camera::{camera}}}",
            "model.model_matrix * camera.camera_position",
        ),
        (
            "several lines",
            "#import khora::std::{\n    model::model,\n    camera::camera as view,\n}",
            "model.model_matrix * view.camera_position",
        ),
        (
            "a group under `#ifdef`, read by its branch",
            "#ifdef KHORA_ABSENT
const POSITION = vec4<f32>();
#else
#import khora::std::{camera::camera}
#endif",
            "camera.camera_position",
        ),
        (
            "a full path in the code",
            "",
            "khora::std::camera::camera.camera_position",
        ),
    ];

    let wrong: Vec<_> = forms
        .into_iter()
        .filter_map(|(form, import, position)| {
            let shader = shader_reading(import, position);
            match replacements_by_edit_of(CAMERA, &[(UNLIT, &shader)], form) {
                1 => None,
                times => Some((form, times)),
            }
        })
        .collect();
    assert!(wrong.is_empty(), "not replaced once: {wrong:?}");
}

/// A pipeline is replaced once when a lib is edited that only another lib it uses
/// imports, in a group or by a full path in its code.
#[test]
fn a_pipeline_is_rebuilt_when_a_lib_changes_that_its_lib_imports() {
    let forms = [
        (
            "a group",
            "#import khora::std::{model::model, camera::camera}",
            "model.model_matrix * camera.camera_position",
        ),
        (
            "a full path in the code",
            "",
            "khora::std::camera::camera.camera_position",
        ),
    ];
    for (form, import, position) in forms {
        let lib = format!(
            "{}\n{import}\nfn khora_position() -> vec4<f32> {{ return {position}; }}\n",
            lib_source(ATTENUATION)
        );
        let shader = shader_reading(
            "#import khora::lighting::{attenuation::khora_position}",
            "khora_position()",
        );
        let overlays = [(ATTENUATION, lib.as_str()), (UNLIT, shader.as_str())];
        let times = replacements_by_edit_of(CAMERA, &overlays, form);
        assert_eq!(times, 1, "{form}");
    }
}

/// A pipeline stays as it is when a lib its shader does not use is edited: one it
/// does not name, one whose path starts another's, one named by a comment, and
/// one it imports without reading anything of it.
#[test]
fn a_pipeline_is_kept_when_a_lib_it_does_not_use_changes() {
    let textures = "khora::std::material_textures::sample_albedo(vec2<f32>())";
    let cases = [
        (
            "not named",
            "khora::std::model",
            "#import khora::std::{camera::camera}",
            "camera.camera_position",
        ),
        (
            "a path that starts another's",
            "khora::std::material",
            "",
            textures,
        ),
        (
            "named by a comment",
            CAMERA,
            "/*\n#import khora::std::camera::camera\n*/",
            "vec4<f32>()",
        ),
        (
            "imported, not read",
            CAMERA,
            "#import khora::std::camera::camera",
            "vec4<f32>()",
        ),
    ];
    let rebuilt: Vec<_> = cases
        .into_iter()
        .filter(|(when, lib, import, position)| {
            let shader = shader_reading(import, position);
            replacements_by_edit_of(lib, &[(UNLIT, &shader)], when) != 0
        })
        .map(|(when, ..)| when)
        .collect();
    assert!(rebuilt.is_empty(), "rebuilt: {rebuilt:?}");
}

/// Code a source is wrong for, and what its error says of it.
struct Mistake {
    what: &'static str,
    code: &'static str,
    /// The text of the line the error points to.
    located: &'static str,
    /// The text of the wrong line, which the error shows with its number.
    shown: &'static str,
    reason: &'static str,
}

/// A mistake of each kind: naga finds the first while parsing, the second while
/// resolving names and the third while validating, where it points to the function.
const MISTAKES: [Mistake; 3] = [
    Mistake {
        what: "a syntax error",
        code: "fn khora_wrong() -> f32 {\n    let half = ;\n    return half;\n}",
        located: "    let half = ;",
        shown: "    let half = ;",
        reason: "expected expression, found \";\"",
    },
    Mistake {
        what: "an unknown function",
        code: "fn khora_wrong() -> f32 {\n    let half = 0.5;\n    return khora_unknown(half);\n}",
        located: "    return khora_unknown(half);",
        shown: "    return khora_unknown(half);",
        reason: "no definition in scope for identifier: `khora_unknown`",
    },
    Mistake {
        what: "a type mismatch in a body",
        code: "fn khora_wrong() -> f32 {\n    let half = 0.5;\n    return vec3<f32>(half);\n}",
        located: "fn khora_wrong() -> f32 {",
        shown: "    return vec3<f32>(half);",
        reason: "does not match the declared return type",
    },
];

/// Returns the number of the only line of `source` reading `text`, counted from 1.
fn line_of(source: &str, text: &str) -> usize {
    let mut found = (1..)
        .zip(source.lines())
        .filter(|(_, line)| *line == text)
        .map(|(number, _)| number);
    let number = found
        .next()
        .unwrap_or_else(|| panic!("`{text}` is a line of the source"));
    assert_eq!(found.next(), None, "`{text}` is one line of the source");
    number
}

/// Asserts that `error` points to the line `located` of `source`, the module
/// `path`, shows its line `shown` beside its number and gives `reason`.
fn assert_locates(
    error: &str,
    (path, source): (&str, &str),
    (located, shown): (&str, &str),
    reason: &str,
    when: &str,
) {
    let place = format!("{path}:{}:", line_of(source, located));
    assert!(error.contains(&place), "{when}: no `{place}` in\n{error}");
    let number = format!("{} ", line_of(source, shown));
    assert!(
        error
            .lines()
            .any(|line| line.trim_start().starts_with(&number) && line.contains(shown.trim())),
        "{when}: `{shown}` is not shown as line {number}in\n{error}"
    );
    assert!(error.contains(reason), "{when}: no `{reason}` in\n{error}");
}

/// Returns `source` with its lines ending as Unix ends them, then as Windows does.
fn each_line_ending(source: &str) -> [(&'static str, String); 2] {
    let unix = source.replace("\r\n", "\n");
    let windows = unix.replace('\n', "\r\n");
    [("LF", unix), ("CRLF", windows)]
}

/// Returns the error `source` gives as the source of the lib `lib`.
fn lib_error(lib: &'static str, source: &str) -> String {
    let sys = WgpuPipelineSystem::new().expect("system init");
    let mut inner = sys.inner.lock().unwrap();
    libs::recompose_lib(&mut inner, lib, source.to_owned())
        .expect_err("the lib is refused")
        .to_string()
}

/// Returns the error `source` gives as the source of the unlit shader.
fn pipeline_error(source: &str) -> String {
    let sys = WgpuPipelineSystem::new().expect("system init");
    sys.set_overlay_source(UNLIT, source.to_owned());
    sys.pipeline(&PipelineLedger::default(), &unlit(Some("fs_main")))
        .expect_err("the shader is refused")
        .to_string()
}

/// The error of a lib that does not compile names the lib and the line of its
/// source, shows that line and gives the reason, whatever ends its lines.
#[test]
fn a_libs_error_says_where_it_is() {
    for mistake in &MISTAKES {
        let written = format!(
            "{}\n\n{}\n\nfn khora_after() -> f32 {{ return 1.0; }}\n",
            lib_source(CAMERA),
            mistake.code
        );
        for (ending, source) in each_line_ending(&written) {
            assert_locates(
                &lib_error(CAMERA, &source),
                (CAMERA, &source),
                (mistake.located, mistake.shown),
                mistake.reason,
                &format!("{}, {ending}", mistake.what),
            );
        }
    }
}

/// The error of a shader that does not compile names the shader and the line of
/// its source, shows that line and gives the reason.
///
/// So it does below lines the build leaves out, below a multi-line import and
/// below a directive.
#[test]
fn a_pipelines_error_says_where_it_is() {
    let heads = [
        ("at the top", ""),
        (
            "below a block compiled out",
            "#ifdef KHORA_ABSENT\nfn khora_absent() -> f32 {\n    return 1.0;\n}\n#endif\n",
        ),
        (
            "below a multi-line import",
            "#import khora::std::{\n    model::model,\n    camera::camera,\n}\n",
        ),
        (
            "below a directive",
            "diagnostic(off, derivative_uniformity);\n",
        ),
    ];
    for mistake in &MISTAKES {
        for (place, head) in heads {
            let written = shader_reading(&format!("{head}{}", mistake.code), "vec4<f32>()");
            for (ending, source) in each_line_ending(&written) {
                assert_locates(
                    &pipeline_error(&source),
                    (UNLIT, &source),
                    (mistake.located, mistake.shown),
                    mistake.reason,
                    &format!("{} {place}, {ending}", mistake.what),
                );
            }
        }
    }
}

/// The error of a shader whose lib is wrong names the lib and the line of the
/// lib's source: here a lib still reading a name the lib it imports has changed.
#[test]
fn a_pipelines_error_in_a_lib_it_imports_names_the_lib() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    let device = PipelineLedger::default();
    let read = "    return uniforms.camera_position;";
    let lib = format!(
        "{}
#import khora::std::camera::camera
fn khora_position() -> vec4<f32> {{
    let uniforms = camera;
{read}
}}
",
        lib_source(ATTENUATION)
    );
    let shader = shader_reading(
        "#import khora::lighting::attenuation::khora_position",
        "khora_position()",
    );
    let renamed = lib_source(CAMERA).replace("camera_position", "camera_place");
    edit(&sys, &device, ATTENUATION, lib.clone());
    edit(&sys, &device, CAMERA, renamed);
    edit(&sys, &device, UNLIT, shader);

    let error = sys
        .pipeline(&device, &unlit(Some("fs_main")))
        .expect_err("the shader is refused")
        .to_string();
    let reason = "camera_position";
    assert_locates(&error, (ATTENUATION, &lib), (read, read), reason, "renamed");
}

/// The error of an import no lib answers names the import and the first line
/// that uses it, in a lib and in a shader.
#[test]
fn a_missing_import_is_named_with_the_line_that_uses_it() {
    let used = "fn khora_wrong() -> f32 { return khora_absent(); }";
    let code = format!("#import khora::std::absent::khora_absent\n\n{used}\n");
    let reason = "required import 'khora::std::absent' not found";

    let lib = format!("{}\n{code}", lib_source(CAMERA));
    let shader = shader_reading(&code, "vec4<f32>()");
    for (ending, source) in each_line_ending(&lib) {
        let error = lib_error(CAMERA, &source);
        assert_locates(&error, (CAMERA, &source), (used, used), reason, ending);
    }
    for (ending, source) in each_line_ending(&shader) {
        let error = pipeline_error(&source);
        assert_locates(&error, (UNLIT, &source), (used, used), reason, ending);
    }
}

/// An error names what a source imports by the path its author knows, never by
/// the name the composer gives it.
#[test]
fn no_internal_name_shows_in_an_error() {
    let cases = [
        (
            "an item the lib lacks",
            "#import khora::lighting::attenuation::khora_absent
fn khora_wrong() -> f32 { return khora_absent(); }",
            "`khora::lighting::attenuation::khora_absent`",
        ),
        (
            "a call of an imported function",
            "#import khora::lighting::attenuation::calculate_attenuation
fn khora_wrong() -> f32 { return calculate_attenuation(); }",
            "khora::lighting::attenuation::calculate_attenuation",
        ),
        (
            "a value of an imported type",
            "#import khora::lighting::structs::PointLight
fn khora_wrong(light: PointLight) -> f32 { return light; }",
            "khora::lighting::structs::PointLight",
        ),
    ];
    for (what, code, name) in cases {
        let lib = format!("{}\n{code}\n", lib_source(CAMERA));
        let shader = shader_reading(code, "vec4<f32>()");
        for error in [lib_error(CAMERA, &lib), pipeline_error(&shader)] {
            assert!(!error.contains("X_naga_oil_"), "{what}: {error}");
            assert!(error.contains(name), "{what}: no `{name}` in\n{error}");
        }
    }
}

/// A path no `#import` reads, its keyword mistyped or another language's, shows
/// in the error as its author wrote it.
#[test]
fn no_internal_name_shows_in_the_error_of_a_mistyped_import() {
    let path = "khora::lighting::structs::";
    let leaking: Vec<_> = [
        format!("#improt {path}{{PointLight, SpotLight}}"),
        format!("use {path}*;"),
    ]
    .into_iter()
    .map(|line| pipeline_error(&shader_reading(&line, "vec4<f32>()")))
    .filter(|error| error.contains("X_naga_oil") || !error.contains(path))
    .collect();
    assert!(leaking.is_empty(), "{}", leaking.join("\n\n"));
}

/// The error of a lib with a wrong import, or without its path, names that lib,
/// even when a lib before it in the engine's order imports it.
#[test]
fn a_libs_error_names_it_when_an_earlier_lib_imports_it() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    let camera = format!(
        "{}
#import khora::lighting::attenuation::calculate_attenuation
fn khora_fade() -> f32 {{ return calculate_attenuation(1.0, 2.0); }}
",
        lib_source(CAMERA)
    );
    edit(&sys, &PipelineLedger::default(), CAMERA, camera.clone());
    assert_held(&sys, CAMERA, &camera, "the premise");

    let engine = lib_source(ATTENUATION);
    let absent = "fn khora_wrong() -> f32 { return khora::std::absent::khora_absent(); }";
    let mut inner = sys.inner.lock().unwrap();
    let mut misnamed = Vec::new();
    for (wrong, reason) in [
        (format!("{engine}\n{absent}\n"), "khora::std::absent"),
        (
            engine.replace("#define_import_path", "// no path:"),
            "#define_import_path",
        ),
    ] {
        let error = libs::recompose_lib(&mut inner, ATTENUATION, wrong)
            .expect_err("the lib is refused")
            .to_string();
        if error.contains(CAMERA) || !error.contains(reason) {
            misnamed.push(error);
        }
    }
    assert!(misnamed.is_empty(), "{}", misnamed.join("\n\n"));
}

/// The error of a missing import, or of a shader def compared that does not
/// exist, gives its line below a shader def's value and below a directive.
#[test]
fn an_errors_line_holds_below_a_shader_def_and_a_directive() {
    let heads = [
        (
            "a shader def",
            "const KHORA_ROWS: u32 = #{MAX_POINT_LIGHTS};\nconst KHORA_COLUMNS: u32 = #{MAX_POINT_LIGHTS};\n",
        ),
        ("a directive", "diagnostic(off, derivative_uniformity);\n"),
    ];
    let mistakes = [
        "fn khora_wrong() -> f32 { return khora::std::absent::khora_absent(); }",
        "#if KHORA_ABSENT == 2",
    ];
    let mut misplaced = Vec::new();
    for (above, head) in heads {
        for mistake in mistakes {
            let written = format!("{head}fn a() {{}}\nfn b() {{}}\n{mistake}");
            let source = shader_reading(&written, "vec4<f32>()");
            let error = pipeline_error(&source);
            let place = format!("{UNLIT}:{}:", line_of(&source, mistake));
            if !error.contains(&place) {
                misplaced.push(format!("below {above}, not at {place}\n{error}"));
            }
        }
    }
    assert!(misplaced.is_empty(), "{}", misplaced.join("\n\n"));
}

/// A path without an item in a comment shows as its author wrote it, on the
/// line of the error: in a shader's comment, and in that of a lib it imports.
#[test]
fn no_internal_name_shows_in_the_comment_of_a_wrong_line() {
    let comment = "// see khora::std::model::{model}";
    let shader = shader_reading(
        &format!("fn khora_wrong() -> f32 {{ return khora_unknown(); }} {comment}"),
        "vec4<f32>()",
    );

    let sys = WgpuPipelineSystem::new().expect("system init");
    let device = PipelineLedger::default();
    let lib = format!(
        "{}
#import khora::std::camera::camera
fn khora_position() -> vec4<f32> {{ return camera.camera_position; }} {comment}
",
        lib_source(ATTENUATION)
    );
    let renamed = lib_source(CAMERA).replace("camera_position", "camera_place");
    let importing = shader_reading(
        "#import khora::lighting::attenuation::khora_position",
        "khora_position()",
    );
    edit(&sys, &device, ATTENUATION, lib);
    edit(&sys, &device, CAMERA, renamed);
    edit(&sys, &device, UNLIT, importing);
    let in_its_lib = sys
        .pipeline(&device, &unlit(Some("fs_main")))
        .expect_err("the shader is refused")
        .to_string();

    let leaking: Vec<_> = [pipeline_error(&shader), in_its_lib]
        .into_iter()
        .filter(|error| error.contains("X_naga_oil") || !error.contains(comment))
        .collect();
    assert!(leaking.is_empty(), "{}", leaking.join("\n\n"));
}

/// The error of a lib declaring a mistyped import path names that lib, not the
/// one importing it, which finds no lib at the right path any more.
#[test]
fn the_error_of_a_mistyped_import_path_names_its_lib() {
    let structs = "khora::lighting::structs";
    let declared = format!("#define_import_path {structs}");
    let mistyped = lib_source(structs).replace(&declared, "#define_import_path khora::struct");

    let error = lib_error("khora::lighting::structs", &mistyped);

    assert!(!error.contains("khora::lighting::uniforms"), "{error}");
    assert!(error.contains(structs), "{error}");
}

/// The error of a `#define` in a lib, where none is allowed, gives its line
/// below a directive.
#[test]
fn the_line_of_a_define_in_a_lib_holds_below_a_directive() {
    let wrong = "#define KHORA_WRONG 3";
    let source = format!(
        "diagnostic(off, derivative_uniformity);\n{}\nfn a() {{}}\n{wrong}\n",
        lib_source(CAMERA)
    );

    let error = lib_error(CAMERA, &source);

    let place = format!("{CAMERA}:{}:", line_of(&source, wrong));
    assert!(error.contains(&place), "not at {place}\n{error}");
}

/// A shader may start with a WGSL directive, which must come before any declaration.
#[test]
fn a_shader_starting_with_a_directive_builds() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    let source = shader_reading("diagnostic(off, derivative_uniformity);", "vec4<f32>()");
    sys.set_overlay_source(UNLIT, source);
    sys.pipeline(&PipelineLedger::default(), &unlit(Some("fs_main")))
        .expect("the shader builds");
}

/// The cube shadow lib and the engine read one near plane: the lib samples the
/// depths the engine's cube face projection writes.
#[test]
fn the_cube_shadow_near_plane_is_the_engines() {
    let lib = lib_source("khora::shadow::sample_cube");
    let declared = lib
        .lines()
        .find_map(|line| line.trim().strip_prefix("const SHADOW_CUBE_NEAR: f32 ="))
        .and_then(|value| value.split(';').next())
        .expect("sample_cube.wgsl declares `const SHADOW_CUBE_NEAR: f32`");
    let near: f32 = declared
        .trim()
        .parse()
        .unwrap_or_else(|e| panic!("sample_cube.wgsl: SHADOW_CUBE_NEAR is `{declared}`: {e}"));
    assert_eq!(
        near,
        ShaderDefs::SHADOW_CUBE_NEAR,
        "SHADOW_CUBE_NEAR differs between lib/shadow/sample_cube.wgsl and `ShaderDefs` in khora-core"
    );
}

/// The error of an `#import` that does not parse points to its line, in a lib
/// and in a shader, whatever ends their lines.
///
/// The lines above it are short and many: an offset wrong by one byte a line
/// falls on another line.
#[test]
fn a_malformed_import_is_shown_at_its_line() {
    let import = "#import khora::std::model{model}";
    let code = format!("{}{import}\n", "//\n".repeat(60));
    let reason = "open brace must follow `::`";

    let lib = format!("{}\n{code}", lib_source(CAMERA));
    for (ending, source) in each_line_ending(&lib) {
        let when = format!("a lib, {ending}");
        let error = lib_error(CAMERA, &source);
        assert_locates(&error, (CAMERA, &source), (import, import), reason, &when);
    }
    let shader = shader_reading(&code, "vec4<f32>()");
    for (ending, source) in each_line_ending(&shader) {
        let when = format!("a shader, {ending}");
        let error = pipeline_error(&source);
        assert_locates(&error, (UNLIT, &source), (import, import), reason, &when);
    }
}

/// Returns the lines of source an error shows, each with its number.
fn shown_lines(error: &str) -> Vec<(usize, &str)> {
    error
        .lines()
        .filter_map(|line| {
            let (number, text) = line.split_once('│')?;
            Some((number.trim().parse().ok()?, text.trim()))
        })
        .collect()
}

/// The error of a source that ends in the middle of a function shows only what
/// its author wrote: a line of the source, or nothing past its end.
#[test]
fn an_unfinished_source_shows_only_its_own_lines() {
    let unfinished = |source: &str, end: &str| format!("{source}\nfn half({end}");
    for end in ["", "\n"] {
        let lib = unfinished(&lib_source(CAMERA), end);
        let shader = unfinished(&shader_reading("", "vec4<f32>()"), end);
        let errors = each_line_ending(&lib)
            .map(|(ending, source)| (CAMERA, ending, lib_error(CAMERA, &source), source))
            .into_iter()
            .chain(
                each_line_ending(&shader)
                    .map(|(ending, source)| (UNLIT, ending, pipeline_error(&source), source)),
            );
        for (path, ending, error, source) in errors {
            let when = format!("{path}, {ending}, ending with {end:?}");
            let shown = shown_lines(&error);
            assert!(!shown.is_empty(), "{when}: no line is shown in\n{error}");
            for (number, text) in shown {
                let written = source.lines().nth(number - 1).unwrap_or_default();
                assert_eq!(text, written.trim(), "{when}: line {number} in\n{error}");
            }
        }
    }
}

/// A shader edited again and again holds one module on the device: the one it
/// last composed.
///
/// An edit that does not compose holds none, and one whose pipeline the device
/// refused holds its own until the next edit, which destroys it.
#[test]
fn an_edited_shader_holds_only_its_newest_module() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    let device = PipelineLedger::default();
    // Two pipelines of the shader share its module.
    let specs = [culling("cs_main", &[]), culling("cs_other", &[])];
    let serve_all = || {
        for spec in &specs {
            sys.compute_pipeline(&device, spec)
                .expect("the culling pipeline is served");
        }
    };
    serve_all();
    assert_eq!(device.modules_held(), 1, "the engine's own");

    let refuse = |refused: bool| device.refuse_pipelines.store(refused, Ordering::Relaxed);
    let half_typed = || "fn half_typed(".to_owned();
    for (edition, source, refused, held) in [
        ("first", culling_edition("first"), false, 1),
        ("half typed", half_typed(), false, 0),
        ("refused", culling_edition("refused"), true, 1),
        ("refused again", culling_edition("refused again"), true, 1),
        ("fixed", culling_edition("fixed"), false, 1),
    ] {
        refuse(refused);
        edit_culling(&sys, &device, source);
        serve_all();
        assert_eq!(device.modules_held(), held, "after the {edition} edit");
    }

    sys.clear_overlays();
    sys.recompose_dirty(&device).expect("the engine's again");
    assert_eq!(device.modules_held(), 1, "once the overlays are dropped");
}

/// Pipelines share a pipeline layout only when they bind the same layouts in
/// the same order, and a rebuild makes no other.
#[test]
fn a_pipeline_layout_is_shared_by_the_same_bind_groups_in_the_same_order() {
    use LayoutKey::{Camera, Model};
    let sys = WgpuPipelineSystem::new().expect("system init");
    let device = PipelineLedger::default();
    let specs: [(&str, &[LayoutKey]); 5] = [
        ("camera", &[Camera]),
        ("camera_again", &[Camera]),
        ("camera_model", &[Camera, Model]),
        ("model_camera", &[Model, Camera]),
        ("unbound", &[]),
    ];
    let assert_bound = |when: &str| {
        for (entry_point, layouts) in specs {
            let id = sys
                .compute_pipeline(&device, &culling(entry_point, layouts))
                .expect("the pipeline is served");
            let expected: Vec<BindGroupLayoutId> = layouts
                .iter()
                .map(|key| {
                    sys.layout(&device, *key, &ShaderVariantKey::empty())
                        .expect("the layout is served")
                })
                .collect();
            assert_eq!(device.groups_of(id), expected, "`{entry_point}`, {when}");
        }
        assert_eq!(device.layouts_made(), 4, "one for each list, {when}");
    };

    assert_bound("first built");
    edit_culling(&sys, &device, culling_edition("edited"));
    assert_bound("rebuilt");
}

/// Every watched pipeline file is a registered pipeline, or lives elsewhere.
///
/// The watcher names a file of `pipelines/` `khora::pipelines::<stem>`, and
/// the hot reload hands over only a module the table registers.
#[test]
fn every_watched_pipeline_file_is_a_registered_pipeline() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/graphics/shader/shaders/pipelines");
    let mut unregistered: Vec<String> = std::fs::read_dir(&dir)
        .expect("pipelines dir")
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let path = e.path();
            (path.extension()? == "wgsl").then(|| path.file_stem()?.to_str().map(str::to_owned))?
        })
        .map(|stem| format!("khora::pipelines::{stem}"))
        .filter(|name| PIPELINE_MODULES.iter().all(|(module, _)| module != name))
        .collect();
    unregistered.sort();
    assert!(
        unregistered.is_empty(),
        "watched pipeline files the PipelineSystem does not know: {unregistered:?}"
    );
}

/// Number of components a mesh vertex format feeds to the shader.
fn vertex_format_components(format: khora_core::renderer::api::pipeline::VertexFormat) -> u32 {
    use khora_core::renderer::api::pipeline::VertexFormat as F;
    match format {
        F::Float32 | F::Uint32 | F::Sint32 => 1,
        F::Float32x2 | F::Uint32x2 | F::Sint32x2 => 2,
        F::Float32x3 | F::Uint32x3 | F::Sint32x3 => 3,
        F::Float32x4 | F::Uint32x4 | F::Sint32x4 => 4,
        other => panic!("mesh vertex format {other:?} has no component count here"),
    }
}

/// Number of components of a shader input type (scalar = 1, vecN = N).
fn shader_input_components(module: &naga::Module, ty: naga::Handle<naga::Type>) -> u32 {
    match module.types[ty].inner {
        naga::TypeInner::Scalar(_) => 1,
        naga::TypeInner::Vector { size, .. } => size as u32,
        ref other => panic!("vertex input of unexpected type {other:?}"),
    }
}

/// One `@location` input of a vertex entry point, and whether the entry point
/// reads it.
struct VertexLocationInput {
    location: u32,
    components: u32,
    read: bool,
}

/// Every `@location(n)` input of the `vs_main` entry point — direct arguments
/// and members of struct arguments — with whether the function body reads it.
fn vs_main_location_inputs(module: &naga::Module) -> Vec<VertexLocationInput> {
    let entry = module
        .entry_points
        .iter()
        .find(|e| e.stage == naga::ShaderStage::Vertex && e.name == "vs_main")
        .expect("vs_main vertex entry point");
    let function = &entry.function;
    let argument_handles = |arg: u32| {
        function
            .expressions
            .iter()
            .filter(move |(_, e)| matches!(e, naga::Expression::FunctionArgument(i) if *i == arg))
            .map(|(h, _)| h)
            .collect::<Vec<_>>()
    };
    let mut inputs = Vec::new();
    for (arg_index, argument) in function.arguments.iter().enumerate() {
        let arg_index = arg_index as u32;
        match (&argument.binding, &module.types[argument.ty].inner) {
            (Some(naga::Binding::Location { location, .. }), _) => {
                inputs.push(VertexLocationInput {
                    location: *location,
                    components: shader_input_components(module, argument.ty),
                    read: !argument_handles(arg_index).is_empty(),
                })
            }
            (None, naga::TypeInner::Struct { members, .. }) => {
                let bases = argument_handles(arg_index);
                for (member_index, member) in members.iter().enumerate() {
                    if let Some(naga::Binding::Location { location, .. }) = member.binding {
                        let read = function.expressions.iter().any(|(_, e)| {
                            matches!(e, naga::Expression::AccessIndex { base, index }
                                if *index == member_index as u32 && bases.contains(base))
                        });
                        inputs.push(VertexLocationInput {
                            location,
                            components: shader_input_components(module, member.ty),
                            read,
                        });
                    }
                }
            }
            _ => {}
        }
    }
    inputs
}

fn compose_pipeline(name: &str) -> naga::Module {
    let sys = WgpuPipelineSystem::new().expect("system init");
    let mut inner = sys.inner.lock().unwrap();
    let defs = inner.base_defs.clone();
    let source = pipeline_source(name);
    inner
        .composer
        .make_naga_module(NagaModuleDescriptor {
            source,
            file_path: name,
            shader_defs: defs,
            shader_type: ShaderType::Wgsl,
            ..Default::default()
        })
        .unwrap_or_else(|e| panic!("compose {name}: {e}"))
}

/// Every pipeline that draws a `Mesh` vertex buffer.
const MESH_PIPELINES: [&str; 5] = [
    "khora::pipelines::lit_forward",
    "khora::pipelines::forward_plus",
    "khora::pipelines::unlit",
    "khora::pipelines::wireframe",
    "khora::pipelines::shadow_pass",
];

/// A mesh pipeline's vertex shader asks only for attributes the mesh vertex
/// provides, at the width the buffer holds.
///
/// Otherwise the pipeline fails to build or reads garbage.
#[test]
fn mesh_pipeline_vertex_inputs_are_in_the_mesh_vertex() {
    use khora_core::renderer::api::gpu_scene::Mesh;
    for name in MESH_PIPELINES {
        let module = compose_pipeline(name);
        let inputs = vs_main_location_inputs(&module);
        assert!(!inputs.is_empty(), "{name}: vs_main has no vertex input");
        for input in inputs {
            let attribute = Mesh::VERTEX_ATTRIBUTES
                .iter()
                .find(|a| a.shader_location == input.location)
                .unwrap_or_else(|| {
                    panic!(
                        "{name}: vs_main reads @location({}) which the mesh vertex does not provide",
                        input.location
                    )
                });
            assert_eq!(
                input.components,
                vertex_format_components(attribute.format),
                "{name}: @location({}) width differs from the mesh vertex ({:?})",
                input.location,
                attribute.format
            );
        }
    }
}

/// The shaders drawn with `Mesh::position_layout` ask for the position alone, and read it.
#[test]
fn position_only_pipelines_ask_for_the_position_alone() {
    for name in [
        "khora::pipelines::wireframe",
        "khora::pipelines::shadow_pass",
    ] {
        let inputs = vs_main_location_inputs(&compose_pipeline(name));
        let asked: Vec<(u32, bool)> = inputs.iter().map(|i| (i.location, i.read)).collect();
        assert_eq!(asked, [(0, true)], "{name}: (location, read)");
    }
}

/// The lit and unlit mesh pipelines take the vertex colour (location 3) and
/// use it: a mesh coloured per vertex must not render white.
#[test]
fn coloured_mesh_pipelines_read_the_vertex_colour() {
    for name in [
        "khora::pipelines::lit_forward",
        "khora::pipelines::forward_plus",
        "khora::pipelines::unlit",
    ] {
        let module = compose_pipeline(name);
        let inputs = vs_main_location_inputs(&module);
        let colour = inputs
            .iter()
            .find(|i| i.location == 3)
            .unwrap_or_else(|| panic!("{name}: vs_main declares no @location(3) colour input"));
        assert_eq!(colour.components, 4, "{name}: vertex colour must be a vec4");
        assert!(
            colour.read,
            "{name}: vs_main declares the vertex colour but never reads it"
        );
    }
}

// ─── KHR_materials_specular ─────────────────────────────────────────────

/// The lit pipelines: the ones that shade with the material.
const LIT_PIPELINES: [&str; 2] = [
    "khora::pipelines::lit_forward",
    "khora::pipelines::forward_plus",
];

/// The group-2 binding of each material texture flag.
fn material_texture_flags() -> [(&'static str, u32); 7] {
    use khora_core::renderer::api::material::bindings::flag;
    [
        (flag::HAS_BASE_COLOR_TEXTURE, 1),
        (flag::HAS_METALLIC_ROUGHNESS_TEXTURE, 2),
        (flag::HAS_NORMAL_MAP, 3),
        (flag::HAS_EMISSIVE_TEXTURE, 4),
        (flag::HAS_OCCLUSION_MAP, 5),
        (flag::HAS_SPECULAR_MAP, 6),
        (flag::HAS_SPECULAR_COLOR_MAP, 7),
    ]
}

/// Composes and validates pipeline `name` under the material `flags`.
fn compose_with_flags(
    sys: &WgpuPipelineSystem,
    name: &str,
    flags: &[&'static str],
) -> naga::Module {
    let mut inner = sys.inner.lock().unwrap();
    let variant = flags
        .iter()
        .fold(ShaderVariantKey::empty(), |variant, flag| {
            variant.flag(flag)
        });
    let mut defs = inner.base_defs.clone();
    for (k, v) in variant.defs() {
        if let ShaderDefScalar::Bool(b) = v {
            defs.insert((*k).to_string(), ShaderDefValue::Bool(*b));
        }
    }
    let source = pipeline_source(name);
    let module = inner
        .composer
        .make_naga_module(NagaModuleDescriptor {
            source,
            file_path: name,
            shader_defs: defs,
            shader_type: ShaderType::Wgsl,
            ..Default::default()
        })
        .unwrap_or_else(|e| panic!("compose {name} ({flags:?}): {e}"));
    Validator::new(ValidationFlags::all(), Capabilities::all())
        .validate(&module)
        .unwrap_or_else(|e| panic!("validate {name} ({flags:?}): {e:?}"));
    module
}

/// The module's group-2 globals, by binding.
fn material_globals(
    module: &naga::Module,
) -> std::collections::BTreeMap<u32, naga::Handle<naga::GlobalVariable>> {
    module
        .global_variables
        .iter()
        .filter_map(|(handle, global)| match global.binding {
            Some(naga::ResourceBinding { group: 2, binding }) => Some((binding, handle)),
            _ => None,
        })
        .collect()
}

/// Returns a function's name without `naga_oil`'s module decoration.
fn undecorated(name: &str) -> &str {
    name.split("X_naga_oil_mod_X").next().unwrap_or(name)
}

fn function_named<'m>(module: &'m naga::Module, name: &str) -> Option<&'m naga::Function> {
    module
        .functions
        .iter()
        .map(|(_, function)| function)
        .find(|function| function.name.as_deref().map(undecorated) == Some(name))
}

fn fs_main(module: &naga::Module) -> &naga::Function {
    &module
        .entry_points
        .iter()
        .find(|e| e.stage == naga::ShaderStage::Fragment && e.name == "fs_main")
        .expect("fs_main fragment entry point")
        .function
}

/// Whether `function`, or a function it calls for a value, has an expression
/// matching `found`.
fn reaches(
    module: &naga::Module,
    function: &naga::Function,
    found: &dyn Fn(&naga::Function, &naga::Expression) -> bool,
    seen: &mut HashSet<naga::Handle<naga::Function>>,
) -> bool {
    function.expressions.iter().any(|(_, expression)| {
        found(function, expression)
            || match expression {
                naga::Expression::CallResult(callee) => {
                    seen.insert(*callee) && reaches(module, &module.functions[*callee], found, seen)
                }
                _ => false,
            }
    })
}

/// Whether `fs_main` reads `global`, directly or through the functions it calls.
fn fragment_reads_global(
    module: &naga::Module,
    global: naga::Handle<naga::GlobalVariable>,
) -> bool {
    let found = |_: &naga::Function, e: &naga::Expression| matches!(e, naga::Expression::GlobalVariable(g) if *g == global);
    reaches(module, fs_main(module), &found, &mut HashSet::new())
}

/// Whether `expression` of `function` is `global` (or a load of it).
fn is_global(
    function: &naga::Function,
    expression: naga::Handle<naga::Expression>,
    global: naga::Handle<naga::GlobalVariable>,
) -> bool {
    match function.expressions[expression] {
        naga::Expression::GlobalVariable(g) => g == global,
        naga::Expression::Load { pointer } => is_global(function, pointer, global),
        _ => false,
    }
}

/// Whether `fs_main` reads member `member` of the struct `global`, directly or
/// through the functions it calls.
fn fragment_reads_member(
    module: &naga::Module,
    global: naga::Handle<naga::GlobalVariable>,
    member: u32,
) -> bool {
    let found = |function: &naga::Function, e: &naga::Expression| {
        matches!(e, naga::Expression::AccessIndex { base, index }
            if *index == member && is_global(function, *base, global))
    };
    reaches(module, fs_main(module), &found, &mut HashSet::new())
}

/// Each specular map is declared at its binding, and sampled, exactly when its flag is set.
///
/// The sampler sits at 8 in every variant; checked for each flag alone, all
/// together, and none.
#[test]
fn lit_pipelines_bind_and_sample_each_specular_map_only_under_its_flag() {
    use khora_core::renderer::api::material::bindings::flag;

    let every_flag: Vec<&'static str> = material_texture_flags()
        .iter()
        .map(|(flag, _)| *flag)
        .collect();
    let variants: [Vec<&'static str>; 4] = [
        vec![],
        vec![flag::HAS_SPECULAR_MAP],
        vec![flag::HAS_SPECULAR_COLOR_MAP],
        every_flag,
    ];
    let sys = WgpuPipelineSystem::new().expect("system init");
    for name in LIT_PIPELINES {
        for flags in &variants {
            let module = compose_with_flags(&sys, name, flags);
            let globals = material_globals(&module);
            let what = format!(
                "{name} {flags:?}: group 2 = {:?}",
                globals.keys().collect::<Vec<_>>()
            );

            // naga_oil drops the globals a variant never reads, so the sampler
            // is only in a module that samples some map; wherever it is, it is
            // at binding 8 and nowhere else.
            for (binding, global) in &globals {
                let is_sampler = matches!(
                    module.types[module.global_variables[*global].ty].inner,
                    naga::TypeInner::Sampler { .. }
                );
                assert_eq!(
                    is_sampler,
                    *binding == 8,
                    "{what}: the sampler belongs at binding 8, found binding {binding}"
                );
            }
            if !flags.is_empty() {
                assert!(
                    globals.contains_key(&8),
                    "{what}: a variant sampling a map has no sampler at binding 8"
                );
            }

            for (flag, binding) in material_texture_flags() {
                let set = flags.contains(&flag);
                match globals.get(&binding) {
                    Some(texture) if set => {
                        assert!(
                            matches!(
                                module.types[module.global_variables[*texture].ty].inner,
                                naga::TypeInner::Image { .. }
                            ),
                            "{what}: binding {binding} ({flag}) is not a texture"
                        );
                        assert!(
                            fragment_reads_global(&module, *texture),
                            "{what}: fs_main never samples {flag} at binding {binding}"
                        );
                    }
                    None if set => panic!("{what}: {flag} set but nothing at binding {binding}"),
                    Some(_) => panic!("{what}: binding {binding} declared without {flag}"),
                    None => {}
                }
            }

            let sampled_textures = module
                .global_variables
                .iter()
                .filter(|(_, g)| matches!(module.types[g.ty].inner, naga::TypeInner::Image { .. }))
                .count();
            assert!(
                sampled_textures <= 16,
                "{what}: {sampled_textures} sampled textures, over the 16 per stage"
            );
        }
    }
}

/// The WGSL `MaterialUniforms` is the Rust one byte for byte: 80 bytes, the
/// specular vec4 at 64, after `pbr_factors`.
#[test]
fn the_wgsl_material_uniforms_mirror_the_rust_layout() {
    use khora_core::renderer::api::material::MaterialUniforms;

    assert_eq!(std::mem::size_of::<MaterialUniforms>(), 80);
    assert_eq!(std::mem::offset_of!(MaterialUniforms, pbr_factors), 48);
    assert_eq!(std::mem::offset_of!(MaterialUniforms, specular), 64);

    let sys = WgpuPipelineSystem::new().expect("system init");
    for name in LIT_PIPELINES {
        let module = compose_with_flags(&sys, name, &[]);
        let uniform = *material_globals(&module)
            .get(&0)
            .unwrap_or_else(|| panic!("{name}: no material uniform at binding 0"));
        let naga::TypeInner::Struct { ref members, span } =
            module.types[module.global_variables[uniform].ty].inner
        else {
            panic!("{name}: the material uniform is not a struct");
        };
        assert_eq!(
            span as usize,
            std::mem::size_of::<MaterialUniforms>(),
            "{name}: WGSL MaterialUniforms size"
        );
        let member = |field: &str| {
            members
                .iter()
                .find(|m| m.name.as_deref() == Some(field))
                .unwrap_or_else(|| panic!("{name}: MaterialUniforms has no `{field}`"))
        };
        assert_eq!(
            member("pbr_factors").offset as usize,
            std::mem::offset_of!(MaterialUniforms, pbr_factors),
            "{name}: pbr_factors offset"
        );
        let specular = member("specular");
        assert_eq!(
            specular.offset as usize,
            std::mem::offset_of!(MaterialUniforms, specular),
            "{name}: specular offset"
        );
        assert!(
            matches!(
                module.types[specular.ty].inner,
                naga::TypeInner::Vector {
                    size: naga::VectorSize::Quad,
                    scalar: naga::Scalar::F32
                }
            ),
            "{name}: specular is a vec4<f32>"
        );
    }
}

/// Every lit fragment shades with the material's specular colour and
/// strength, with or without specular maps.
#[test]
fn lit_fragments_read_the_material_specular_factors() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    for name in LIT_PIPELINES {
        let module = compose_with_flags(&sys, name, &[]);
        let uniform = *material_globals(&module)
            .get(&0)
            .unwrap_or_else(|| panic!("{name}: no material uniform at binding 0"));
        let naga::TypeInner::Struct { ref members, .. } =
            module.types[module.global_variables[uniform].ty].inner
        else {
            panic!("{name}: the material uniform is not a struct");
        };
        let specular = members
            .iter()
            .position(|m| m.name.as_deref() == Some("specular"))
            .unwrap_or_else(|| panic!("{name}: MaterialUniforms has no `specular`"));
        assert!(
            fragment_reads_member(&module, uniform, specular as u32),
            "{name}: fs_main never reads material.specular"
        );
    }
}

/// The shared Fresnel term takes the F90 the specular strength sets:
/// `fresnel_schlick(cos, f0, f90)`.
#[test]
fn fresnel_schlick_takes_an_f90() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    for name in LIT_PIPELINES {
        let module = compose_with_flags(&sys, name, &[]);
        let fresnel = function_named(&module, "fresnel_schlick")
            .unwrap_or_else(|| panic!("{name}: no fresnel_schlick in the composed module"));
        assert_eq!(
            fresnel.arguments.len(),
            3,
            "{name}: fresnel_schlick(cos_theta, f0, f90)"
        );
    }
}

/// `sample_specular` reads the strength map as a scalar,
/// `sample_specular_color` the colour map as rgb.
#[test]
fn material_textures_sample_specular_as_a_scalar_and_specular_colour_as_rgb() {
    use khora_core::renderer::api::material::bindings::flag;

    let sys = WgpuPipelineSystem::new().expect("system init");
    for name in LIT_PIPELINES {
        let module = compose_with_flags(
            &sys,
            name,
            &[flag::HAS_SPECULAR_MAP, flag::HAS_SPECULAR_COLOR_MAP],
        );
        let result = |function: &str| {
            let found = function_named(&module, function)
                .unwrap_or_else(|| panic!("{name}: no {function} in the composed module"));
            let result = found
                .result
                .as_ref()
                .unwrap_or_else(|| panic!("{name}: {function} returns nothing"));
            module.types[result.ty].inner.clone()
        };
        assert!(
            matches!(
                result("sample_specular"),
                naga::TypeInner::Scalar(naga::Scalar::F32)
            ),
            "{name}: sample_specular returns an f32"
        );
        assert!(
            matches!(
                result("sample_specular_color"),
                naga::TypeInner::Vector {
                    size: naga::VectorSize::Tri,
                    scalar: naga::Scalar::F32
                }
            ),
            "{name}: sample_specular_color returns a vec3<f32>"
        );
    }
}

/// Each call's result expression, with the arguments it was called with.
type Calls =
    std::collections::HashMap<naga::Handle<naga::Expression>, Vec<naga::Handle<naga::Expression>>>;

/// The `Call` statements of `block`, nested blocks included: each call's
/// result expression with the arguments it was computed from.
fn call_arguments(block: &naga::Block, calls: &mut Calls) {
    for statement in block.iter() {
        match statement {
            naga::Statement::Call {
                arguments,
                result: Some(result),
                ..
            } => {
                calls.insert(*result, arguments.clone());
            }
            naga::Statement::Block(inner) => call_arguments(inner, calls),
            naga::Statement::If { accept, reject, .. } => {
                call_arguments(accept, calls);
                call_arguments(reject, calls);
            }
            naga::Statement::Loop {
                body, continuing, ..
            } => {
                call_arguments(body, calls);
                call_arguments(continuing, calls);
            }
            _ => {}
        }
    }
}

/// The expressions `expression` is computed from, a call's result included
/// (through the arguments it was called with).
fn operands(
    function: &naga::Function,
    calls: &Calls,
    expression: naga::Handle<naga::Expression>,
) -> Vec<naga::Handle<naga::Expression>> {
    use naga::Expression as E;
    match &function.expressions[expression] {
        E::Binary { left, right, .. } => vec![*left, *right],
        E::Unary { expr, .. } | E::Splat { value: expr, .. } | E::Load { pointer: expr } => {
            vec![*expr]
        }
        E::AccessIndex { base, .. } => vec![*base],
        E::Access { base, index } => vec![*base, *index],
        E::Swizzle { vector, .. } => vec![*vector],
        E::Compose { components, .. } => components.clone(),
        E::Math {
            arg,
            arg1,
            arg2,
            arg3,
            ..
        } => [Some(*arg), *arg1, *arg2, *arg3]
            .into_iter()
            .flatten()
            .collect(),
        E::Select {
            condition,
            accept,
            reject,
        } => vec![*condition, *accept, *reject],
        E::As { expr, .. } => vec![*expr],
        E::CallResult(_) => calls.get(&expression).cloned().unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Whether `expression` is computed, at any depth, from `found`.
fn computed_from(
    function: &naga::Function,
    calls: &Calls,
    expression: naga::Handle<naga::Expression>,
    found: &dyn Fn(naga::Handle<naga::Expression>) -> bool,
) -> bool {
    found(expression)
        || operands(function, calls, expression)
            .into_iter()
            .any(|operand| computed_from(function, calls, operand, found))
}

/// Whether `expression` reaches `target` along some path that is never
/// multiplied by a value computed from `weight`.
fn reaches_unweighted(
    function: &naga::Function,
    calls: &Calls,
    expression: naga::Handle<naga::Expression>,
    target: &dyn Fn(naga::Handle<naga::Expression>) -> bool,
    weight: &dyn Fn(naga::Handle<naga::Expression>) -> bool,
) -> bool {
    if target(expression) {
        return true;
    }
    // A product weights the paths through one factor by the other factor.
    if let naga::Expression::Binary {
        op: naga::BinaryOperator::Multiply,
        left,
        right,
    } = function.expressions[expression]
    {
        let through = |factor, other| {
            !computed_from(function, calls, other, weight)
                && reaches_unweighted(function, calls, factor, target, weight)
        };
        return through(left, right) || through(right, left);
    }
    operands(function, calls, expression)
        .into_iter()
        .any(|operand| reaches_unweighted(function, calls, operand, target, weight))
}

/// A specular strength of 0 removes a non-metal's reflection, the environment's included.
///
/// In the split-sum, the LUT's bias `B` (`brdf.y`) is scaled by the grazing
/// reflectance as the scale is; at the default strength that factor is exactly 1.
#[test]
fn the_ibl_split_sum_bias_is_scaled_by_the_specular_strength() {
    let sys = WgpuPipelineSystem::new().expect("system init");
    for name in LIT_PIPELINES {
        let module = compose_with_flags(&sys, name, &[]);
        let ibl = function_named(&module, "ibl_ambient")
            .unwrap_or_else(|| panic!("{name}: no ibl_ambient in the composed module"));
        let argument = |wanted: &str| {
            ibl.arguments
                .iter()
                .position(|a| a.name.as_deref() == Some(wanted))
                .unwrap_or_else(|| panic!("{name}: ibl_ambient has no `{wanted}` argument"))
                as u32
        };
        let (brdf, dielectric) = (argument("brdf"), argument("dielectric"));
        let mut calls = std::collections::HashMap::new();
        call_arguments(&ibl.body, &mut calls);

        let is_bias = |e: naga::Handle<naga::Expression>| {
            matches!(ibl.expressions[e], naga::Expression::AccessIndex { base, index: 1 }
                if matches!(ibl.expressions[base], naga::Expression::FunctionArgument(i) if i == brdf))
        };
        let is_dielectric = |e: naga::Handle<naga::Expression>| matches!(ibl.expressions[e], naga::Expression::FunctionArgument(i) if i == dielectric);
        let result = ibl
            .body
            .iter()
            .find_map(|statement| match statement {
                naga::Statement::Return { value: Some(value) } => Some(*value),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{name}: ibl_ambient returns nothing"));

        assert!(
            computed_from(ibl, &calls, result, &is_bias),
            "{name}: ibl_ambient does not read the LUT bias brdf.y at all"
        );
        assert!(
            !reaches_unweighted(ibl, &calls, result, &is_bias, &is_dielectric),
            "{name}: the LUT bias brdf.y reaches the ambient unscaled by the specular \
             strength — a dielectric of specular 0 still reflects prefiltered * brdf.y"
        );
    }
}

// ─── The UI quad's corners, evaluated on the composed vertex shader ─────────
//
// The composed `vs_main` runs on the CPU, for a unit instance at the origin with
// UVs over [0, 1] and an identity projection: a vertex's UV and clip position
// are then its corner. Pinning the WGSL text would break on any equivalent rewrite.

/// A value of the vertex-shader evaluator.
#[derive(Debug, Clone, PartialEq)]
enum Val {
    Bool(bool),
    U32(u32),
    I32(i32),
    F32(f32),
    /// A vector, a matrix (its columns), a struct or a fixed array.
    Composite(Vec<Val>),
    /// A runtime-sized array: every element is the same.
    Repeat(Box<Val>),
    /// A pointer: a root variable and the indices walked from it.
    Ptr(Root, Vec<usize>),
    /// Anything the evaluator does not model (texture samples, …).
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Root {
    Local(naga::Handle<naga::LocalVariable>),
    Global(naga::Handle<naga::GlobalVariable>),
}

/// How a block ended.
enum Flow {
    Next,
    Break,
    Return(Val),
}

/// Runs one entry point of a composed module on the CPU, straight-line code
/// and branches only.
struct VertexEval<'m> {
    module: &'m naga::Module,
    function: &'m naga::Function,
    args: Vec<Val>,
    locals: std::collections::HashMap<naga::Handle<naga::LocalVariable>, Val>,
    globals: std::collections::HashMap<naga::Handle<naga::GlobalVariable>, Val>,
    cache: std::collections::HashMap<naga::Handle<naga::Expression>, Val>,
}

fn scalar_zero(kind: naga::ScalarKind) -> Val {
    match kind {
        naga::ScalarKind::Float | naga::ScalarKind::AbstractFloat => Val::F32(0.0),
        naga::ScalarKind::Uint => Val::U32(0),
        naga::ScalarKind::Sint | naga::ScalarKind::AbstractInt => Val::I32(0),
        naga::ScalarKind::Bool => Val::Bool(false),
    }
}

/// A value of type `ty`: zero, or with `mock` the mock inputs (identity
/// matrices, all ones in a vector named `size` or `uv_max`).
fn value_of(
    module: &naga::Module,
    ty: naga::Handle<naga::Type>,
    name: Option<&str>,
    mock: bool,
) -> Val {
    match &module.types[ty].inner {
        naga::TypeInner::Scalar(scalar) => scalar_zero(scalar.kind),
        naga::TypeInner::Vector { size, scalar } => {
            let ones = mock && matches!(name, Some("size" | "uv_max"));
            let component = match (ones, scalar_zero(scalar.kind)) {
                (true, Val::F32(_)) => Val::F32(1.0),
                (_, zero) => zero,
            };
            Val::Composite(vec![component; *size as usize])
        }
        naga::TypeInner::Matrix { columns, rows, .. } => Val::Composite(
            (0..*columns as usize)
                .map(|c| {
                    Val::Composite(
                        (0..*rows as usize)
                            .map(|r| Val::F32(if mock && r == c { 1.0 } else { 0.0 }))
                            .collect(),
                    )
                })
                .collect(),
        ),
        naga::TypeInner::Struct { members, .. } => Val::Composite(
            members
                .iter()
                .map(|m| value_of(module, m.ty, m.name.as_deref(), mock))
                .collect(),
        ),
        naga::TypeInner::Array { base, size, .. } => match size {
            naga::ArraySize::Constant(n) => {
                Val::Composite(vec![value_of(module, *base, None, mock); n.get() as usize])
            }
            _ => Val::Repeat(Box::new(value_of(module, *base, None, mock))),
        },
        _ => Val::Unknown,
    }
}

fn index_into(value: Val, index: usize) -> Val {
    match value {
        Val::Ptr(root, mut path) => {
            path.push(index);
            Val::Ptr(root, path)
        }
        Val::Composite(items) => items.get(index).cloned().unwrap_or(Val::Unknown),
        Val::Repeat(item) => *item,
        _ => Val::Unknown,
    }
}

fn as_index(value: &Val) -> Option<usize> {
    match value {
        Val::U32(i) => Some(*i as usize),
        Val::I32(i) if *i >= 0 => Some(*i as usize),
        _ => None,
    }
}

fn scalar_binary(op: naga::BinaryOperator, left: &Val, right: &Val) -> Val {
    use naga::BinaryOperator as B;
    match (left, right) {
        (Val::F32(a), Val::F32(b)) => match op {
            B::Add => Val::F32(a + b),
            B::Subtract => Val::F32(a - b),
            B::Multiply => Val::F32(a * b),
            B::Divide => Val::F32(a / b),
            B::Equal => Val::Bool(a == b),
            B::NotEqual => Val::Bool(a != b),
            B::Less => Val::Bool(a < b),
            B::LessEqual => Val::Bool(a <= b),
            B::Greater => Val::Bool(a > b),
            B::GreaterEqual => Val::Bool(a >= b),
            _ => Val::Unknown,
        },
        (Val::U32(a), Val::U32(b)) => match op {
            B::Add => Val::U32(a.wrapping_add(*b)),
            B::Subtract => Val::U32(a.wrapping_sub(*b)),
            B::Multiply => Val::U32(a.wrapping_mul(*b)),
            B::Divide if *b != 0 => Val::U32(a / b),
            B::Modulo if *b != 0 => Val::U32(a % b),
            B::Equal => Val::Bool(a == b),
            B::NotEqual => Val::Bool(a != b),
            B::Less => Val::Bool(a < b),
            B::LessEqual => Val::Bool(a <= b),
            B::Greater => Val::Bool(a > b),
            B::GreaterEqual => Val::Bool(a >= b),
            B::And => Val::U32(a & b),
            B::InclusiveOr => Val::U32(a | b),
            B::ExclusiveOr => Val::U32(a ^ b),
            B::ShiftLeft => Val::U32(a.wrapping_shl(*b)),
            B::ShiftRight => Val::U32(a.wrapping_shr(*b)),
            _ => Val::Unknown,
        },
        (Val::I32(a), Val::I32(b)) => match op {
            B::Add => Val::I32(a.wrapping_add(*b)),
            B::Subtract => Val::I32(a.wrapping_sub(*b)),
            B::Multiply => Val::I32(a.wrapping_mul(*b)),
            B::Divide if *b != 0 => Val::I32(a / b),
            B::Modulo if *b != 0 => Val::I32(a % b),
            B::Equal => Val::Bool(a == b),
            B::NotEqual => Val::Bool(a != b),
            B::Less => Val::Bool(a < b),
            B::LessEqual => Val::Bool(a <= b),
            B::Greater => Val::Bool(a > b),
            B::GreaterEqual => Val::Bool(a >= b),
            B::And => Val::I32(a & b),
            B::InclusiveOr => Val::I32(a | b),
            B::ExclusiveOr => Val::I32(a ^ b),
            _ => Val::Unknown,
        },
        (Val::I32(a), Val::U32(b)) => match op {
            B::ShiftLeft => Val::I32(a.wrapping_shl(*b)),
            B::ShiftRight => Val::I32(a.wrapping_shr(*b)),
            _ => Val::Unknown,
        },
        (Val::Bool(a), Val::Bool(b)) => match op {
            B::LogicalAnd | B::And => Val::Bool(*a && *b),
            B::LogicalOr | B::InclusiveOr => Val::Bool(*a || *b),
            B::Equal => Val::Bool(a == b),
            B::NotEqual => Val::Bool(a != b),
            _ => Val::Unknown,
        },
        _ => Val::Unknown,
    }
}

fn is_matrix(value: &Val) -> bool {
    matches!(value, Val::Composite(columns) if matches!(columns.first(), Some(Val::Composite(_))))
}

fn binary(op: naga::BinaryOperator, left: Val, right: Val) -> Val {
    match (left, right) {
        (Val::Unknown, _) | (_, Val::Unknown) => Val::Unknown,
        // matrix × vector: the sum of the columns weighted by the vector.
        (matrix, Val::Composite(vector))
            if op == naga::BinaryOperator::Multiply
                && is_matrix(&matrix)
                && !vector.iter().any(|v| matches!(v, Val::Composite(_))) =>
        {
            let Val::Composite(columns) = matrix else {
                return Val::Unknown;
            };
            let mut sum: Option<Val> = None;
            for (column, weight) in columns.into_iter().zip(vector) {
                let term = binary(naga::BinaryOperator::Multiply, column, weight);
                sum = Some(match sum {
                    None => term,
                    Some(acc) => binary(naga::BinaryOperator::Add, acc, term),
                });
            }
            sum.unwrap_or(Val::Unknown)
        }
        (Val::Composite(a), Val::Composite(b)) if a.len() == b.len() => Val::Composite(
            a.into_iter()
                .zip(b)
                .map(|(x, y)| binary(op, x, y))
                .collect(),
        ),
        (Val::Composite(a), scalar) => Val::Composite(
            a.into_iter()
                .map(|x| binary(op, x, scalar.clone()))
                .collect(),
        ),
        (scalar, Val::Composite(b)) => Val::Composite(
            b.into_iter()
                .map(|y| binary(op, scalar.clone(), y))
                .collect(),
        ),
        (a, b) => scalar_binary(op, &a, &b),
    }
}

fn cast(value: Val, kind: naga::ScalarKind, convert: bool) -> Val {
    use naga::ScalarKind as K;
    match value {
        Val::Composite(items) => {
            Val::Composite(items.into_iter().map(|v| cast(v, kind, convert)).collect())
        }
        Val::F32(f) => match (kind, convert) {
            (K::Float, _) => Val::F32(f),
            (K::Uint, true) => Val::U32(f as u32),
            (K::Uint, false) => Val::U32(f.to_bits()),
            (K::Sint, true) => Val::I32(f as i32),
            (K::Sint, false) => Val::I32(f.to_bits() as i32),
            (K::Bool, _) => Val::Bool(f != 0.0),
            _ => Val::Unknown,
        },
        Val::U32(u) => match (kind, convert) {
            (K::Float, true) => Val::F32(u as f32),
            (K::Float, false) => Val::F32(f32::from_bits(u)),
            (K::Uint, _) => Val::U32(u),
            (K::Sint, _) => Val::I32(u as i32),
            (K::Bool, _) => Val::Bool(u != 0),
            _ => Val::Unknown,
        },
        Val::I32(i) => match (kind, convert) {
            (K::Float, true) => Val::F32(i as f32),
            (K::Float, false) => Val::F32(f32::from_bits(i as u32)),
            (K::Uint, _) => Val::U32(i as u32),
            (K::Sint, _) => Val::I32(i),
            (K::Bool, _) => Val::Bool(i != 0),
            _ => Val::Unknown,
        },
        Val::Bool(b) => match kind {
            K::Float => Val::F32(if b { 1.0 } else { 0.0 }),
            K::Uint => Val::U32(u32::from(b)),
            K::Sint => Val::I32(i32::from(b)),
            K::Bool => Val::Bool(b),
            _ => Val::Unknown,
        },
        _ => Val::Unknown,
    }
}

/// `f` applied component by component over up to three operands, broadcasting
/// a scalar against a vector.
fn componentwise(args: &[Val], f: &dyn Fn(&[f32]) -> f32) -> Val {
    let width = args.iter().find_map(|a| match a {
        Val::Composite(items) => Some(items.len()),
        _ => None,
    });
    let component = |arg: &Val, i: usize| -> Option<f32> {
        match arg {
            Val::F32(f) => Some(*f),
            Val::Composite(items) => match items.get(i) {
                Some(Val::F32(f)) => Some(*f),
                _ => None,
            },
            _ => None,
        }
    };
    let at = |i: usize| -> Option<Val> {
        let operands: Option<Vec<f32>> = args.iter().map(|a| component(a, i)).collect();
        operands.map(|o| Val::F32(f(&o)))
    };
    match width {
        None => at(0).unwrap_or(Val::Unknown),
        Some(n) => (0..n)
            .map(at)
            .collect::<Option<Vec<Val>>>()
            .map(Val::Composite)
            .unwrap_or(Val::Unknown),
    }
}

impl<'m> VertexEval<'m> {
    fn new(module: &'m naga::Module, entry: &'m naga::EntryPoint, vertex_index: u32) -> Self {
        let function = &entry.function;
        let builtin = |binding: &Option<naga::Binding>| match binding {
            Some(naga::Binding::BuiltIn(naga::BuiltIn::VertexIndex)) => {
                Some(Val::U32(vertex_index))
            }
            Some(naga::Binding::BuiltIn(naga::BuiltIn::InstanceIndex)) => Some(Val::U32(0)),
            _ => None,
        };
        let args = function
            .arguments
            .iter()
            .map(|arg| match builtin(&arg.binding) {
                Some(v) => v,
                None => match &module.types[arg.ty].inner {
                    naga::TypeInner::Struct { members, .. } => Val::Composite(
                        members
                            .iter()
                            .map(|m| {
                                builtin(&m.binding)
                                    .unwrap_or_else(|| value_of(module, m.ty, None, false))
                            })
                            .collect(),
                    ),
                    _ => value_of(module, arg.ty, None, false),
                },
            })
            .collect();
        let globals = module
            .global_variables
            .iter()
            .map(|(h, g)| (h, value_of(module, g.ty, g.name.as_deref(), true)))
            .collect();
        let mut eval = Self {
            module,
            function,
            args,
            locals: std::collections::HashMap::new(),
            globals,
            cache: std::collections::HashMap::new(),
        };
        for (h, local) in function.local_variables.iter() {
            let value = match local.init {
                Some(init) => eval.eval(init),
                None => value_of(module, local.ty, None, false),
            };
            eval.locals.insert(h, value);
        }
        eval
    }

    fn read(&self, root: Root, path: &[usize]) -> Val {
        let mut value = match root {
            Root::Local(h) => self.locals.get(&h).cloned().unwrap_or(Val::Unknown),
            Root::Global(h) => self.globals.get(&h).cloned().unwrap_or(Val::Unknown),
        };
        for &i in path {
            value = index_into(value, i);
        }
        value
    }

    fn write(&mut self, pointer: Val, value: Val) {
        let Val::Ptr(Root::Local(h), path) = pointer else {
            return;
        };
        let Some(mut slot) = self.locals.get_mut(&h) else {
            return;
        };
        for &i in &path {
            slot = match slot {
                Val::Composite(items) => match items.get_mut(i) {
                    Some(item) => item,
                    None => return,
                },
                _ => return,
            };
        }
        *slot = value;
    }

    fn eval(&mut self, h: naga::Handle<naga::Expression>) -> Val {
        if let Some(v) = self.cache.get(&h) {
            return v.clone();
        }
        let value = match &self.function.expressions[h] {
            naga::Expression::Literal(literal) => match *literal {
                naga::Literal::F32(f) => Val::F32(f),
                naga::Literal::F64(f) => Val::F32(f as f32),
                naga::Literal::U32(u) => Val::U32(u),
                naga::Literal::I32(i) => Val::I32(i),
                naga::Literal::Bool(b) => Val::Bool(b),
                naga::Literal::AbstractInt(i) => Val::I32(i as i32),
                naga::Literal::AbstractFloat(f) => Val::F32(f as f32),
                _ => Val::Unknown,
            },
            naga::Expression::ZeroValue(ty) => value_of(self.module, *ty, None, false),
            naga::Expression::Compose { ty, components } => {
                let values: Vec<Val> = components
                    .clone()
                    .into_iter()
                    .map(|c| self.eval(c))
                    .collect();
                match &self.module.types[*ty].inner {
                    // `vec4(v.xy, 0.0, 1.0)`: vector components flatten.
                    naga::TypeInner::Vector { .. } => Val::Composite(
                        values
                            .into_iter()
                            .flat_map(|v| match v {
                                Val::Composite(items) => items,
                                scalar => vec![scalar],
                            })
                            .collect(),
                    ),
                    _ => Val::Composite(values),
                }
            }
            naga::Expression::Access { base, index } => {
                let (base, index) = (*base, *index);
                let base = self.eval(base);
                match as_index(&self.eval(index)) {
                    Some(i) => index_into(base, i),
                    None => Val::Unknown,
                }
            }
            naga::Expression::AccessIndex { base, index } => {
                let index = *index as usize;
                let base = self.eval(*base);
                index_into(base, index)
            }
            naga::Expression::Splat { size, value } => {
                let size = *size as usize;
                Val::Composite(vec![self.eval(*value); size])
            }
            naga::Expression::Swizzle {
                size,
                vector,
                pattern,
            } => {
                let (size, pattern) = (*size as usize, *pattern);
                match self.eval(*vector) {
                    Val::Composite(items) => Val::Composite(
                        pattern[..size]
                            .iter()
                            .map(|c| items.get(*c as usize).cloned().unwrap_or(Val::Unknown))
                            .collect(),
                    ),
                    _ => Val::Unknown,
                }
            }
            naga::Expression::FunctionArgument(i) => {
                self.args.get(*i as usize).cloned().unwrap_or(Val::Unknown)
            }
            naga::Expression::GlobalVariable(g) => Val::Ptr(Root::Global(*g), Vec::new()),
            naga::Expression::LocalVariable(l) => Val::Ptr(Root::Local(*l), Vec::new()),
            naga::Expression::Load { pointer } => match self.eval(*pointer) {
                Val::Ptr(root, path) => self.read(root, &path),
                _ => Val::Unknown,
            },
            naga::Expression::Unary { op, expr } => {
                let op = *op;
                match (op, self.eval(*expr)) {
                    (naga::UnaryOperator::Negate, Val::F32(f)) => Val::F32(-f),
                    (naga::UnaryOperator::Negate, Val::I32(i)) => Val::I32(-i),
                    (naga::UnaryOperator::LogicalNot, Val::Bool(b)) => Val::Bool(!b),
                    (naga::UnaryOperator::BitwiseNot, Val::U32(u)) => Val::U32(!u),
                    (naga::UnaryOperator::BitwiseNot, Val::I32(i)) => Val::I32(!i),
                    _ => Val::Unknown,
                }
            }
            naga::Expression::Binary { op, left, right } => {
                let (op, left, right) = (*op, *left, *right);
                let left = self.eval(left);
                let right = self.eval(right);
                binary(op, left, right)
            }
            naga::Expression::Select {
                condition,
                accept,
                reject,
            } => {
                let (condition, accept, reject) = (*condition, *accept, *reject);
                let condition = self.eval(condition);
                let accept = self.eval(accept);
                let reject = self.eval(reject);
                match (condition, accept, reject) {
                    (Val::Bool(c), a, r) => {
                        if c {
                            a
                        } else {
                            r
                        }
                    }
                    (Val::Composite(c), Val::Composite(a), Val::Composite(r)) => Val::Composite(
                        c.into_iter()
                            .zip(a.into_iter().zip(r))
                            .map(|(c, (a, r))| if c == Val::Bool(true) { a } else { r })
                            .collect(),
                    ),
                    _ => Val::Unknown,
                }
            }
            naga::Expression::Math {
                fun,
                arg,
                arg1,
                arg2,
                ..
            } => {
                let (fun, arg, arg1, arg2) = (*fun, *arg, *arg1, *arg2);
                let mut args = vec![self.eval(arg)];
                args.extend(arg1.map(|a| self.eval(a)));
                args.extend(arg2.map(|a| self.eval(a)));
                match fun {
                    naga::MathFunction::Mix => {
                        componentwise(&args, &|o| o[0] + (o[1] - o[0]) * o[2])
                    }
                    naga::MathFunction::Min => componentwise(&args, &|o| o[0].min(o[1])),
                    naga::MathFunction::Max => componentwise(&args, &|o| o[0].max(o[1])),
                    naga::MathFunction::Clamp => {
                        componentwise(&args, &|o| o[0].max(o[1]).min(o[2]))
                    }
                    naga::MathFunction::Abs => componentwise(&args, &|o| o[0].abs()),
                    naga::MathFunction::Floor => componentwise(&args, &|o| o[0].floor()),
                    naga::MathFunction::Fract => componentwise(&args, &|o| o[0] - o[0].floor()),
                    _ => Val::Unknown,
                }
            }
            naga::Expression::As {
                expr,
                kind,
                convert,
            } => {
                let (kind, convert) = (*kind, convert.is_some());
                let value = self.eval(*expr);
                cast(value, kind, convert)
            }
            _ => Val::Unknown,
        };
        self.cache.insert(h, value.clone());
        value
    }

    fn exec(&mut self, block: &'m naga::Block) -> Flow {
        for statement in block.iter() {
            match statement {
                naga::Statement::Emit(range) => {
                    for h in range.clone() {
                        self.eval(h);
                    }
                }
                naga::Statement::Block(inner) => match self.exec(inner) {
                    Flow::Next => {}
                    other => return other,
                },
                naga::Statement::If {
                    condition,
                    accept,
                    reject,
                } => {
                    let taken = match self.eval(*condition) {
                        Val::Bool(true) => accept,
                        Val::Bool(false) => reject,
                        other => panic!(
                            "vs_main branches on a value the evaluator cannot model: {other:?}"
                        ),
                    };
                    match self.exec(taken) {
                        Flow::Next => {}
                        other => return other,
                    }
                }
                naga::Statement::Switch { selector, cases } => {
                    let selected = self.eval(*selector);
                    let start = cases
                        .iter()
                        .position(|case| match (&case.value, &selected) {
                            (naga::SwitchValue::U32(v), Val::U32(s)) => v == s,
                            (naga::SwitchValue::I32(v), Val::I32(s)) => v == s,
                            _ => false,
                        })
                        .or_else(|| {
                            cases
                                .iter()
                                .position(|case| case.value == naga::SwitchValue::Default)
                        });
                    if let Some(start) = start {
                        for case in &cases[start..] {
                            match self.exec(&case.body) {
                                Flow::Next if case.fall_through => continue,
                                Flow::Next | Flow::Break => break,
                                ret @ Flow::Return(_) => return ret,
                            }
                        }
                    }
                }
                naga::Statement::Break => return Flow::Break,
                naga::Statement::Return { value } => {
                    let value = value.map(|v| self.eval(v)).unwrap_or(Val::Unknown);
                    return Flow::Return(value);
                }
                naga::Statement::Store { pointer, value } => {
                    let (pointer, value) = (*pointer, *value);
                    let pointer = self.eval(pointer);
                    let value = self.eval(value);
                    self.write(pointer, value);
                }
                naga::Statement::Loop { .. } => {
                    panic!(
                        "vs_main loops; the evaluator models straight-line code and branches only"
                    )
                }
                naga::Statement::Call { .. } => {
                    panic!("vs_main calls a function; the evaluator does not follow calls")
                }
                _ => {}
            }
        }
        Flow::Next
    }
}

fn floats(value: &Val) -> Option<Vec<f32>> {
    match value {
        Val::Composite(items) => items
            .iter()
            .map(|v| match v {
                Val::F32(f) => Some(*f),
                _ => None,
            })
            .collect(),
        _ => None,
    }
}

/// Returns the corner of a unit quad the composed UI `vs_main` puts vertex `vertex_index` on.
///
/// Read from its UV and checked against its clip-space position, which must agree.
fn ui_corner(module: &naga::Module, vertex_index: u32) -> (f32, f32) {
    let entry = module
        .entry_points
        .iter()
        .find(|e| e.stage == naga::ShaderStage::Vertex && e.name == "vs_main")
        .expect("vs_main vertex entry point");
    let result = entry
        .function
        .result
        .as_ref()
        .expect("vs_main returns its vertex");
    let naga::TypeInner::Struct { members, .. } = &module.types[result.ty].inner else {
        panic!("vs_main returns a struct of varyings");
    };
    let member = |wanted: &dyn Fn(&naga::Binding) -> bool| {
        members
            .iter()
            .position(|m| m.binding.as_ref().is_some_and(wanted))
    };
    let uv_at = member(&|b| matches!(b, naga::Binding::Location { location: 0, .. }))
        .expect("vs_main outputs the quad's UV at location 0");
    let position_at =
        member(&|b| matches!(b, naga::Binding::BuiltIn(naga::BuiltIn::Position { .. })))
            .expect("vs_main outputs a clip position");

    let mut eval = VertexEval::new(module, entry, vertex_index);
    let Flow::Return(Val::Composite(out)) = eval.exec(&entry.function.body) else {
        panic!("vertex {vertex_index}: vs_main returned no value the evaluator could read");
    };
    let uv = floats(&out[uv_at])
        .unwrap_or_else(|| panic!("vertex {vertex_index}: the UV is not a float vector"));
    let clip = floats(&out[position_at]).unwrap_or_else(|| {
        panic!("vertex {vertex_index}: the clip position is not a float vector")
    });
    assert_eq!(
        (clip[0], clip[1]),
        (uv[0], uv[1]),
        "vertex {vertex_index}: the corner the quad is drawn at differs from the corner it samples"
    );
    (uv[0], uv[1])
}

/// UI quad vertices 0..3 follow strip order: (0,0), (1,0), (0,1), (1,1).
///
/// So triangles (0,1,2) and (1,2,3) cover the quad with no gap and no overlap.
#[test]
fn ui_shader_corners_follow_strip_order() {
    let module = compose_pipeline("khora::pipelines::ui");

    let corners: Vec<(f32, f32)> = (0..4).map(|v| ui_corner(&module, v)).collect();

    assert_eq!(
        corners,
        [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)],
        "the UI quad's vertices 0..3 must follow triangle-strip order"
    );
}

/// `khora::pipelines::ui_text` composes and validates, with the quad
/// pipeline's entry points `vs_main` and `fs_main`.
#[test]
fn the_ui_text_pipeline_composes_and_validates() {
    let module = compose_pipeline("khora::pipelines::ui_text");

    Validator::new(ValidationFlags::all(), Capabilities::all())
        .validate(&module)
        .unwrap_or_else(|e| panic!("validate khora::pipelines::ui_text: {e:?}"));
    let entries: Vec<(naga::ShaderStage, &str)> = module
        .entry_points
        .iter()
        .map(|entry| (entry.stage, entry.name.as_str()))
        .collect();
    assert!(
        entries.contains(&(naga::ShaderStage::Vertex, "vs_main")),
        "a vertex entry point vs_main: {entries:?}"
    );
    assert!(
        entries.contains(&(naga::ShaderStage::Fragment, "fs_main")),
        "a fragment entry point fs_main: {entries:?}"
    );
}

/// The `ui_text` shader binds exactly what the UI lane's layout declares.
///
/// Projection at 0.0, glyph instances at 1.0, mask atlas at 2.0, colour atlas
/// at 2.1, sampler at 2.2; the lane's own test (`khora-lanes` `ui::text`) pins
/// the same set.
#[test]
fn the_ui_text_shader_binds_exactly_what_the_ui_lane_layout_declares() {
    let module = compose_pipeline("khora::pipelines::ui_text");

    let bound: std::collections::BTreeSet<(u32, u32, &str)> = module
        .global_variables
        .iter()
        .filter_map(|(_, var)| {
            let binding = var.binding.as_ref()?;
            let slot = match module.types[var.ty].inner {
                naga::TypeInner::Image { .. } => "texture",
                naga::TypeInner::Sampler { .. } => "sampler",
                _ => match var.space {
                    naga::AddressSpace::Uniform => "uniform",
                    naga::AddressSpace::Storage { .. } => "storage",
                    _ => "other",
                },
            };
            Some((binding.group, binding.binding, slot))
        })
        .collect();

    let expected: std::collections::BTreeSet<(u32, u32, &str)> = [
        (0, 0, "uniform"),
        (1, 0, "storage"),
        (2, 0, "texture"),
        (2, 1, "texture"),
        (2, 2, "sampler"),
    ]
    .into_iter()
    .collect();
    assert_eq!(bound, expected);
}

/// Glyph vertices 0..3 of `ui_text` follow strip order, each sampling its
/// corner of the glyph's rect.
#[test]
fn ui_text_shader_corners_follow_strip_order() {
    let module = compose_pipeline("khora::pipelines::ui_text");

    let corners: Vec<(f32, f32)> = (0..4).map(|v| ui_corner(&module, v)).collect();

    assert_eq!(
        corners,
        [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)],
        "the glyph quad's vertices 0..3 must follow triangle-strip order"
    );
}

/// `ui_text`'s `GlyphInstance` is the UI lane's 64-byte instance.
///
/// `pos` at 0, `size` 8, `color` 16, `params` 32, `uv_min` 48, `uv_max` 56: the
/// storage array the shader reads at 1.0 strides 64 bytes.
#[test]
fn the_ui_text_glyph_instance_mirrors_the_ui_lane_instance_layout() {
    let module = compose_pipeline("khora::pipelines::ui_text");

    let storage = module
        .global_variables
        .iter()
        .find(|(_, var)| {
            var.binding
                .as_ref()
                .is_some_and(|b| b.group == 1 && b.binding == 0)
        })
        .map(|(_, var)| var.ty)
        .expect("a storage array at 1.0");
    let naga::TypeInner::Array { base, stride, .. } = module.types[storage].inner else {
        panic!("1.0 is an array of glyph instances");
    };
    assert_eq!(stride, 64, "a glyph instance is sixty-four bytes");
    let naga::TypeInner::Struct { ref members, span } = module.types[base].inner else {
        panic!("a glyph instance is a struct");
    };
    assert_eq!(span, 64);
    let offsets: Vec<(&str, u32)> = members
        .iter()
        .map(|m| (m.name.as_deref().unwrap_or("?"), m.offset))
        .collect();
    assert_eq!(
        offsets,
        [
            ("pos", 0),
            ("size", 8),
            ("color", 16),
            ("params", 32),
            ("uv_min", 48),
            ("uv_max", 56),
        ]
    );
}
