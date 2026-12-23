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

//! The [`PipelineSystem`] backend: composes the engine's WGSL with `naga_oil`
//! and caches layouts, shader modules and pipelines.
//! See the book: how-to/add-a-shader.md, "Add a shader".

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use khora_core::renderer::api::command::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindGroupLayoutId,
};
use khora_core::renderer::api::pipeline::{
    ComputePipelineId, ComputePipelineKey, ComputePipelineSpec, LayoutCacheKey, LayoutKey,
    PipelineKey, PipelineLayoutId, PipelineSpec, RenderPipelineId,
};
use khora_core::renderer::api::shader::defs::ShaderDefs;
use khora_core::renderer::api::shader::ShaderModuleId;
use khora_core::renderer::api::shader::ShaderVariantKey;
use khora_core::renderer::error::{RenderError, ResourceError};
use khora_core::renderer::traits::{GraphicsDevice, PipelineSystem};

use dependencies::{affected_compute_pipelines, affected_render_pipelines};
use libs::{compose_libs, engine_lib_sources, recompose_lib};
use naga_oil::compose::{Composer, ShaderDefValue};
use overlays::Overlays;
use rebuild::{
    build_compute_pipeline, build_render_pipeline, drop_modules, layout_label,
    rebuild_compute_pipeline, rebuild_render_pipeline,
};

mod dependencies;
mod libs;
mod overlays;
mod rebuild;

/// (logical import path, source) for each composable lib module.
const LIB_MODULES: &[(&str, &str)] = &[
    (
        "khora::std::camera",
        include_str!("../../shader/shaders/lib/std/camera.wgsl"),
    ),
    (
        "khora::std::model",
        include_str!("../../shader/shaders/lib/std/model.wgsl"),
    ),
    (
        "khora::std::material",
        include_str!("../../shader/shaders/lib/std/material.wgsl"),
    ),
    (
        "khora::std::material_textures",
        include_str!("../../shader/shaders/lib/std/material_textures.wgsl"),
    ),
    (
        "khora::std::vertex",
        include_str!("../../shader/shaders/lib/std/vertex.wgsl"),
    ),
    (
        "khora::lighting::structs",
        include_str!("../../shader/shaders/lib/lighting/structs.wgsl"),
    ),
    (
        "khora::lighting::uniforms",
        include_str!("../../shader/shaders/lib/lighting/uniforms.wgsl"),
    ),
    (
        "khora::lighting::attenuation",
        include_str!("../../shader/shaders/lib/lighting/attenuation.wgsl"),
    ),
    (
        "khora::lighting::pbr",
        include_str!("../../shader/shaders/lib/lighting/pbr.wgsl"),
    ),
    (
        "khora::shadow::bindings",
        include_str!("../../shader/shaders/lib/shadow/bindings.wgsl"),
    ),
    (
        "khora::shadow::sample_2d",
        include_str!("../../shader/shaders/lib/shadow/sample_2d.wgsl"),
    ),
    (
        "khora::shadow::sample_cube",
        include_str!("../../shader/shaders/lib/shadow/sample_cube.wgsl"),
    ),
];

/// (logical name, source) for each composable pipeline module.
const PIPELINE_MODULES: &[(&str, &str)] = &[
    (
        "khora::pipelines::lit_forward",
        include_str!("../../shader/shaders/pipelines/lit_forward.wgsl"),
    ),
    (
        "khora::pipelines::forward_plus",
        include_str!("../../shader/shaders/pipelines/forward_plus.wgsl"),
    ),
    (
        "khora::pipelines::unlit",
        include_str!("../../shader/shaders/pipelines/unlit.wgsl"),
    ),
    (
        "khora::pipelines::wireframe",
        include_str!("../../shader/shaders/pipelines/wireframe.wgsl"),
    ),
    (
        "khora::pipelines::shadow_pass",
        include_str!("../../shader/shaders/pipelines/shadow_pass.wgsl"),
    ),
    (
        "khora::pipelines::light_culling",
        include_str!("../../shader/shaders/pipelines/light_culling.wgsl"),
    ),
    (
        "khora::pipelines::ui",
        include_str!("../../shader/shaders/pipelines/ui.wgsl"),
    ),
    (
        "khora::pipelines::ui_text",
        include_str!("../../shader/shaders/pipelines/ui_text.wgsl"),
    ),
    (
        "khora::pipelines::grid",
        include_str!("../../shader/shaders/pipelines/grid.wgsl"),
    ),
    (
        "khora::pipelines::gizmo",
        include_str!("../../shader/shaders/pipelines/gizmo.wgsl"),
    ),
    (
        "khora::pipelines::ibl_sky",
        include_str!("../../shader/shaders/pipelines/ibl_sky.wgsl"),
    ),
    (
        "khora::pipelines::ibl_irradiance",
        include_str!("../../shader/shaders/pipelines/ibl_irradiance.wgsl"),
    ),
    (
        "khora::pipelines::ibl_prefilter",
        include_str!("../../shader/shaders/pipelines/ibl_prefilter.wgsl"),
    ),
    (
        "khora::pipelines::ibl_brdf_lut",
        include_str!("../../shader/shaders/pipelines/ibl_brdf_lut.wgsl"),
    ),
    (
        "khora::pipelines::skybox",
        include_str!("../../shader/shaders/pipelines/skybox.wgsl"),
    ),
    (
        "khora::pipelines::ibl_equirect",
        include_str!("../../shader/shaders/pipelines/ibl_equirect.wgsl"),
    ),
    (
        "khora::pipelines::mip_downsample",
        include_str!("../../shader/shaders/pipelines/mip_downsample.wgsl"),
    ),
];

/// A pipeline built on the device, with the spec it is built from.
struct Cached<Id, Spec> {
    id: Id,
    spec: Spec,
}

/// Mutable interior state behind the system's `Mutex`.
struct Inner {
    composer: Composer,
    /// The source the composer holds each registered lib from, by import path.
    composed_libs: HashMap<&'static str, String>,
    base_defs: HashMap<String, ShaderDefValue>,
    layouts: HashMap<LayoutCacheKey, BindGroupLayoutId>,
    /// Every pipeline layout, by the bind group layouts it holds in order: the
    /// device has no way to destroy one, so a rebuild takes it again.
    pipeline_layouts: HashMap<Vec<BindGroupLayoutId>, PipelineLayoutId>,
    modules: HashMap<(String, ShaderVariantKey), ShaderModuleId>,
    /// Every render pipeline built, with its spec: a hot reload rebuilds it in
    /// place under its key.
    render_pipelines: HashMap<PipelineKey, Cached<RenderPipelineId, PipelineSpec>>,
    /// Every compute pipeline built, with its spec, as the render ones.
    compute_pipelines: HashMap<ComputePipelineKey, Cached<ComputePipelineId, ComputePipelineSpec>>,
    /// The hot-reload sources laid over the engine's.
    overlays: Overlays,
}

/// Builds a composer holding the engine's lib modules from their own sources, with `base_defs`.
fn engine_composer(base_defs: &HashMap<String, ShaderDefValue>) -> Result<Composer, RenderError> {
    compose_libs(LIB_MODULES, base_defs)
}

/// Returns whether `logical_path` is a lib or a pipeline the engine registers.
fn is_registered(logical_path: &str) -> bool {
    (LIB_MODULES.iter().chain(PIPELINE_MODULES)).any(|(path, _)| *path == logical_path)
}

/// The wgpu/`naga_oil` [`PipelineSystem`] backend, put in `runtime.backends`
/// as `Arc<dyn PipelineSystem>`.
///
/// Holds its one lock across device calls: the device's lock is the leaf below
/// it, and the device never calls back into this system.
pub struct WgpuPipelineSystem {
    inner: Mutex<Inner>,
}

impl WgpuPipelineSystem {
    /// Builds the system with every engine lib module composed; needs no graphics device.
    ///
    /// # Errors
    ///
    /// Fails when an engine lib module does not compose.
    pub fn new() -> Result<Self, RenderError> {
        let base_defs: HashMap<String, ShaderDefValue> = HashMap::from([
            (
                "MAX_DIRECTIONAL_LIGHTS".to_string(),
                ShaderDefValue::UInt(ShaderDefs::MAX_DIRECTIONAL_LIGHTS),
            ),
            (
                "MAX_POINT_LIGHTS".to_string(),
                ShaderDefValue::UInt(ShaderDefs::MAX_POINT_LIGHTS),
            ),
            (
                "MAX_SPOT_LIGHTS".to_string(),
                ShaderDefValue::UInt(ShaderDefs::MAX_SPOT_LIGHTS),
            ),
            (
                "MAX_LIGHTS_PER_TILE".to_string(),
                ShaderDefValue::UInt(ShaderDefs::MAX_LIGHTS_PER_TILE),
            ),
        ]);

        let composer = engine_composer(&base_defs)?;

        Ok(Self {
            inner: Mutex::new(Inner {
                composer,
                composed_libs: engine_lib_sources(),
                base_defs,
                layouts: HashMap::new(),
                pipeline_layouts: HashMap::new(),
                modules: HashMap::new(),
                render_pipelines: HashMap::new(),
                compute_pipelines: HashMap::new(),
                overlays: Overlays::default(),
            }),
        })
    }
}

impl PipelineSystem for WgpuPipelineSystem {
    fn layout(
        &self,
        device: &dyn GraphicsDevice,
        key: LayoutKey,
        variant: &ShaderVariantKey,
    ) -> Result<BindGroupLayoutId, RenderError> {
        let mut inner = lock(&self.inner)?;
        let cache_key = LayoutCacheKey::Named(key, variant.clone());
        if let Some(id) = inner.layouts.get(&cache_key) {
            return Ok(*id);
        }
        let entries = key.entries(variant);
        let id = device
            .create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: Some(layout_label(key)),
                entries: &entries,
            })
            .map_err(RenderError::ResourceError)?;
        inner.layouts.insert(cache_key, id);
        Ok(id)
    }

    fn inline_layout(
        &self,
        device: &dyn GraphicsDevice,
        label: &'static str,
        entries: &[BindGroupLayoutEntry],
    ) -> Result<BindGroupLayoutId, RenderError> {
        let mut inner = lock(&self.inner)?;
        let cache_key = LayoutCacheKey::Inline(label);
        if let Some(id) = inner.layouts.get(&cache_key) {
            return Ok(*id);
        }
        let id = device
            .create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: Some(label),
                entries,
            })
            .map_err(RenderError::ResourceError)?;
        inner.layouts.insert(cache_key, id);
        Ok(id)
    }

    fn pipeline(
        &self,
        device: &dyn GraphicsDevice,
        spec: &PipelineSpec,
    ) -> Result<RenderPipelineId, RenderError> {
        let mut inner = lock(&self.inner)?;
        let key = spec.key();
        if let Some(cached) = inner.render_pipelines.get(&key) {
            return Ok(cached.id);
        }
        let id = build_render_pipeline(&mut inner, device, spec)?;
        let spec = spec.clone();
        inner.render_pipelines.insert(key, Cached { id, spec });
        Ok(id)
    }

    fn compute_pipeline(
        &self,
        device: &dyn GraphicsDevice,
        spec: &ComputePipelineSpec,
    ) -> Result<ComputePipelineId, RenderError> {
        let mut inner = lock(&self.inner)?;
        let key = spec.key();
        if let Some(cached) = inner.compute_pipelines.get(&key) {
            return Ok(cached.id);
        }
        let id = build_compute_pipeline(&mut inner, device, spec)?;
        let spec = spec.clone();
        inner.compute_pipelines.insert(key, Cached { id, spec });
        Ok(id)
    }

    fn composes(&self, logical_path: &str) -> bool {
        is_registered(logical_path)
    }

    fn set_overlay_source(&self, logical_path: &str, source: String) {
        let mut inner = match lock(&self.inner) {
            Ok(g) => g,
            Err(_) => {
                log::error!("set_overlay_source: pipeline-system mutex poisoned");
                return;
            }
        };
        inner.overlays.set(logical_path, source);
        log::info!("shader hot-reload: overlay source set for `{logical_path}`");
    }

    fn clear_overlays(&self) {
        let mut inner = match lock(&self.inner) {
            Ok(g) => g,
            Err(_) => {
                log::error!("clear_overlays: pipeline-system mutex poisoned");
                return;
            }
        };
        let overlaid = inner.overlays.clear();
        if overlaid.is_empty() {
            return;
        }
        // The composer is built afresh from the engine's sources rather than
        // patched module by module.
        match engine_composer(&inner.base_defs) {
            Ok(composer) => {
                inner.composer = composer;
                inner.composed_libs = engine_lib_sources();
                inner.overlays.composer_rebuilt(&overlaid);
                log::info!(
                    "shader hot-reload: {} overlays dropped: the engine's modules are used",
                    overlaid.len()
                );
            }
            Err(error) => {
                log::error!("shader hot-reload: the engine's modules do not compose: {error}");
            }
        }
    }

    fn recompose_dirty(&self, device: &dyn GraphicsDevice) -> Result<(), RenderError> {
        let mut inner = lock(&self.inner)?;
        let Some((dirty, rebuilt)) = inner.overlays.take_dirty() else {
            return Ok(());
        };

        // Each dirty lib recomposes in the engine's lib order, all or nothing:
        // one that fails leaves every other lib composed. A dirty name that is
        // no registered lib adds nothing to the composer: a pipeline overlay
        // is composed by its name when the pipeline is built.
        for (path, _) in LIB_MODULES {
            if !dirty.iter().any(|name| name == path) {
                continue;
            }
            if let Err(e) = recompose_lib(&mut inner, path) {
                log::error!(
                    "shader hot-reload: failed to recompose lib `{path}`, \
                     keeping previous module: {e}"
                );
                // The bad overlay is dropped, so the next edit can recover
                // and no recompose fails on it again.
                inner.overlays.sources.remove(*path);
            }
        }

        // Each affected pipeline is rebuilt in place under its key. A rebuilt
        // composer affects every cached pipeline.
        let (affected_render, affected_compute) = if rebuilt {
            drop_modules(&mut inner, device, |_| true);
            (
                inner.render_pipelines.keys().cloned().collect(),
                inner.compute_pipelines.keys().cloned().collect(),
            )
        } else {
            (
                affected_render_pipelines(&inner, &dirty),
                affected_compute_pipelines(&inner, &dirty),
            )
        };

        // Every variant of a dirty module recomposes on its next build, and so
        // does the module of every pipeline a changed lib affects.
        let stale: HashSet<&str> = affected_render
            .iter()
            .map(|key| key.shader)
            .chain(affected_compute.iter().map(|key| key.shader))
            .chain(dirty.iter().map(String::as_str))
            .collect();
        drop_modules(&mut inner, device, |name| stale.contains(name));

        for key in affected_render {
            rebuild_render_pipeline(&mut inner, device, &key);
        }
        for key in affected_compute {
            rebuild_compute_pipeline(&mut inner, device, &key);
        }
        Ok(())
    }
}

fn lock(m: &Mutex<Inner>) -> Result<std::sync::MutexGuard<'_, Inner>, RenderError> {
    m.lock()
        .map_err(|_| backend_err("WgpuPipelineSystem mutex poisoned"))
}

fn backend_err(msg: &str) -> RenderError {
    RenderError::ResourceError(ResourceError::BackendError(msg.to_owned()))
}

fn compose_err(path: &str, e: naga_oil::compose::ComposerError) -> RenderError {
    backend_err(&format!("naga_oil compose error in {path}: {e}"))
}

#[cfg(test)]
mod tests;
