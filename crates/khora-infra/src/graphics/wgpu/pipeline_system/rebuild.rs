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

//! Composing a pipeline, building it on the device, and rebuilding it in place.

use std::borrow::Cow;
use std::collections::HashMap;

use khora_core::renderer::api::command::{BindGroupLayoutDescriptor, BindGroupLayoutId};
use khora_core::renderer::api::pipeline::{
    ComputePipelineDescriptor, ComputePipelineId, ComputePipelineKey, ComputePipelineSpec,
    LayoutKey, LayoutSpec, PipelineKey, PipelineLayoutDescriptor, PipelineLayoutId, PipelineSpec,
    RenderPipelineDescriptor, RenderPipelineId,
};
use khora_core::renderer::api::shader::defs::ShaderDefs;
use khora_core::renderer::api::shader::{ShaderDefScalar, ShaderVariantKey};
use khora_core::renderer::api::shader::{ShaderModuleDescriptor, ShaderModuleId, ShaderSourceData};
use khora_core::renderer::error::RenderError;
use khora_core::renderer::traits::GraphicsDevice;

use super::dependencies::resolve_pipeline_source;
use super::libs::{catch_panic, renew_composer};
use super::{backend_err, compose_err, Inner};
use naga::valid::{Capabilities, ValidationFlags, Validator};
use naga_oil::compose::{Composer, NagaModuleDescriptor, ShaderDefValue, ShaderType};

/// Builds the render pipeline of `spec` on `device`, with its layouts and module.
///
/// # Errors
///
/// When a layout, the shader module or the pipeline cannot be built.
pub(super) fn build_render_pipeline(
    inner: &mut Inner,
    device: &dyn GraphicsDevice,
    spec: &PipelineSpec,
) -> Result<RenderPipelineId, RenderError> {
    let descriptor = render_descriptor(inner, device, spec)?;
    device
        .create_render_pipeline(&descriptor)
        .map_err(RenderError::ResourceError)
}

/// Builds the compute pipeline of `spec` on `device`, with its layouts and module.
///
/// # Errors
///
/// When a layout, the shader module or the pipeline cannot be built.
pub(super) fn build_compute_pipeline(
    inner: &mut Inner,
    device: &dyn GraphicsDevice,
    spec: &ComputePipelineSpec,
) -> Result<ComputePipelineId, RenderError> {
    let descriptor = compute_descriptor(inner, device, spec)?;
    device
        .create_compute_pipeline(&descriptor)
        .map_err(RenderError::ResourceError)
}

/// Rebuilds the render pipeline cached under `key`, under its own id: a lane
/// keeps the id it was given from frame to frame, and draws with the new one.
///
/// On any failure (WGSL half typed, say) it logs and keeps the last working
/// pipeline.
pub(super) fn rebuild_render_pipeline(
    inner: &mut Inner,
    device: &dyn GraphicsDevice,
    key: &PipelineKey,
) {
    let Some(cached) = inner.render_pipelines.get(key) else {
        return;
    };
    let (id, spec) = (cached.id, cached.spec.clone());
    let replaced = render_descriptor(inner, device, &spec).and_then(|descriptor| {
        device
            .replace_render_pipeline(id, &descriptor)
            .map_err(RenderError::ResourceError)
    });
    log_rebuild(spec.label, spec.shader, replaced);
}

/// Rebuilds the compute pipeline cached under `key`, as
/// [`rebuild_render_pipeline`] does a render one.
pub(super) fn rebuild_compute_pipeline(
    inner: &mut Inner,
    device: &dyn GraphicsDevice,
    key: &ComputePipelineKey,
) {
    let Some(cached) = inner.compute_pipelines.get(key) else {
        return;
    };
    let (id, spec) = (cached.id, cached.spec.clone());
    let replaced = compute_descriptor(inner, device, &spec).and_then(|descriptor| {
        device
            .replace_compute_pipeline(id, &descriptor)
            .map_err(RenderError::ResourceError)
    });
    log_rebuild(spec.label, spec.shader, replaced);
}

/// Returns what the device builds the render pipeline of `spec` from, its
/// layouts and its module made on the way.
fn render_descriptor<'a>(
    inner: &mut Inner,
    device: &dyn GraphicsDevice,
    spec: &'a PipelineSpec,
) -> Result<RenderPipelineDescriptor<'a>, RenderError> {
    let layout = pipeline_layout(
        inner,
        device,
        spec.label,
        &spec.bind_group_layouts,
        &spec.variant,
    )?;
    let module = make_module(inner, device, spec.shader, &spec.variant)?;
    Ok(RenderPipelineDescriptor {
        label: Some(Cow::Borrowed(spec.label)),
        vertex_shader_module: module,
        vertex_entry_point: Cow::Borrowed(spec.vs_entry),
        fragment_shader_module: spec.fs_entry.map(|_| module),
        fragment_entry_point: spec.fs_entry.map(Cow::Borrowed),
        vertex_buffers_layout: Cow::Borrowed(&spec.vertex_buffers),
        layout: Some(layout),
        primitive_state: spec.primitive,
        depth_stencil_state: spec.depth_stencil.clone(),
        color_target_states: Cow::Borrowed(&spec.color_targets),
        multisample_state: spec.multisample,
    })
}

/// Returns what the device builds the compute pipeline of `spec` from, as
/// [`render_descriptor`] does for a render one.
fn compute_descriptor<'a>(
    inner: &mut Inner,
    device: &dyn GraphicsDevice,
    spec: &'a ComputePipelineSpec,
) -> Result<ComputePipelineDescriptor<'a>, RenderError> {
    let layout = pipeline_layout(
        inner,
        device,
        spec.label,
        &spec.bind_group_layouts,
        &spec.variant,
    )?;
    let module = make_module(inner, device, spec.shader, &spec.variant)?;
    Ok(ComputePipelineDescriptor {
        label: Some(Cow::Borrowed(spec.label)),
        layout: Some(layout),
        shader_module: module,
        entry_point: Cow::Borrowed(spec.entry_point),
    })
}

/// Logs how the rebuild of the pipeline `label` from `shader` went.
fn log_rebuild(label: &str, shader: &str, replaced: Result<(), RenderError>) {
    match replaced {
        Ok(()) => log::info!("shader hot-reload: rebuilt pipeline `{label}`"),
        Err(error) => log::error!(
            "shader hot-reload: could not rebuild `{label}` from `{shader}` — keeping previous \
             pipeline: {error}"
        ),
    }
}

/// Returns the pipeline layout holding `layouts`, in order, under `variant`: one
/// for every pipeline of the same layouts, labelled by the first.
fn pipeline_layout(
    inner: &mut Inner,
    device: &dyn GraphicsDevice,
    label: &'static str,
    layouts: &[LayoutSpec],
    variant: &ShaderVariantKey,
) -> Result<PipelineLayoutId, RenderError> {
    let ids = layouts
        .iter()
        .map(|layout| resolve_layout(inner, device, layout, variant))
        .collect::<Result<Vec<BindGroupLayoutId>, RenderError>>()?;
    if let Some(id) = inner.pipeline_layouts.get(&ids) {
        return Ok(*id);
    }
    let id = device
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some(Cow::Borrowed(label)),
            bind_group_layouts: &ids,
        })
        .map_err(RenderError::ResourceError)?;
    inner.pipeline_layouts.insert(ids, id);
    Ok(id)
}

/// Destroys the cached shader modules whose name `stale` holds for: each is
/// composed again on its next use.
pub(super) fn drop_modules(
    inner: &mut Inner,
    device: &dyn GraphicsDevice,
    stale: impl Fn(&str) -> bool,
) {
    inner.modules.retain(|(name, _), id| {
        if !stale(name) {
            return true;
        }
        if let Err(error) = device.destroy_shader_module(*id) {
            log::warn!("shader hot-reload: failed to destroy the module of `{name}`: {error}");
        }
        false
    });
}

/// Resolves a single [`LayoutSpec`] to a cached [`BindGroupLayoutId`].
pub(super) fn resolve_layout(
    inner: &mut Inner,
    device: &dyn GraphicsDevice,
    spec: &LayoutSpec,
    variant: &ShaderVariantKey,
) -> Result<BindGroupLayoutId, RenderError> {
    let cache_key = spec.cache_key(variant);
    if let Some(id) = inner.layouts.get(&cache_key) {
        return Ok(*id);
    }
    let (label, entries): (&str, Vec<_>) = match spec {
        LayoutSpec::Named(key) => (layout_label(*key), key.entries(variant)),
        LayoutSpec::Inline { label, entries } => (label, entries.to_vec()),
    };
    let id = device
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some(label),
            entries: &entries,
        })
        .map_err(RenderError::ResourceError)?;
    inner.layouts.insert(cache_key, id);
    Ok(id)
}

/// Composes (or reuses) the shader module for `name` under `variant`.
pub(super) fn make_module(
    inner: &mut Inner,
    device: &dyn GraphicsDevice,
    name: &str,
    variant: &ShaderVariantKey,
) -> Result<ShaderModuleId, RenderError> {
    let mkey = (name.to_string(), variant.clone());
    if let Some(id) = inner.modules.get(&mkey) {
        return Ok(*id);
    }
    // Overlay (hot-reload) source wins over the embedded source.
    let source = resolve_pipeline_source(inner, name)
        .ok_or_else(|| backend_err(&format!("pipeline `{name}` not registered")))?;
    let patched = inject_float_defs(&source);

    // Global defs + per-variant overlays.
    let mut defs = inner.base_defs.clone();
    for (k, v) in variant.defs() {
        defs.insert(
            (*k).to_string(),
            match v {
                ShaderDefScalar::Bool(b) => ShaderDefValue::Bool(*b),
                ShaderDefScalar::Int(i) => ShaderDefValue::Int(*i),
                ShaderDefScalar::UInt(u) => ShaderDefValue::UInt(*u),
            },
        );
    }

    let composer = &mut inner.composer;
    let wgsl = match catch_panic(name, || compose_wgsl(composer, name, &patched, defs)) {
        Ok(composed) => composed?,
        Err(panicked) => {
            renew_composer(inner)?;
            return Err(panicked);
        }
    };

    let id = device
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some(name),
            source: ShaderSourceData::Wgsl(Cow::Owned(wgsl)),
        })
        .map_err(RenderError::ResourceError)?;
    inner.modules.insert(mkey, id);
    Ok(id)
}

/// Composes the shader `name` from its `source` with `defs`, and returns it
/// validated, as plain WGSL.
fn compose_wgsl(
    composer: &mut Composer,
    name: &str,
    source: &str,
    defs: HashMap<String, ShaderDefValue>,
) -> Result<String, RenderError> {
    let module = composer
        .make_naga_module(NagaModuleDescriptor {
            source,
            file_path: name,
            shader_defs: defs,
            shader_type: ShaderType::Wgsl,
            ..Default::default()
        })
        .map_err(|e| compose_err(name, e))?;

    let module_info = Validator::new(ValidationFlags::all(), Capabilities::all())
        .validate(&module)
        .map_err(|e| backend_err(&format!("naga validation error in {name}: {e:?}")))?;

    naga::back::wgsl::write_string(
        &module,
        &module_info,
        naga::back::wgsl::WriterFlags::empty(),
    )
    .map_err(|e| backend_err(&format!("WGSL emit error in {name}: {e}")))
}

pub(super) fn layout_label(key: LayoutKey) -> &'static str {
    match key {
        LayoutKey::Camera => "khora_camera_layout",
        LayoutKey::Model => "khora_model_layout",
        LayoutKey::Material => "khora_material_layout",
        LayoutKey::Lighting => "khora_lighting_layout",
        LayoutKey::LightingBuffer => "khora_lighting_buffer_layout",
    }
}

/// Prepends the float shader constants (`SHADOW_CUBE_NEAR`) to a source as `const`s.
///
/// A `naga_oil` shader def holds only integers and booleans.
pub(super) fn inject_float_defs(source: &str) -> String {
    let mut out = String::with_capacity(source.len() + 64);
    out.push_str(&format!(
        "const SHADOW_CUBE_NEAR: f32 = {};\n",
        ShaderDefs::SHADOW_CUBE_NEAR
    ));
    out.push_str(source);
    out
}
