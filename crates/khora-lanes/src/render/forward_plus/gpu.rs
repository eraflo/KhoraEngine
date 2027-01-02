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

//! GPU resources of the lane: creation, release, and the layouts and
//! pipeline specs they are built from.

use super::g3;
use super::ForwardPlusGpuResources;
use crate::render::culling::mesh_cull_mode;
use crate::render::util::dynamic_uniform_ring_buffer::{
    DEFAULT_MAX_ELEMENTS, MIN_UNIFORM_ALIGNMENT,
};
use crate::render::util::target_state::{
    scene_color_targets, scene_depth_state, scene_multisample,
};
use crate::render::util::variant_pipelines::Surface;
use crate::render::util::{DynamicUniformRingBuffer, UniformRingBuffer};
use khora_core::lane::io::TargetKey;
use khora_core::renderer::api::gpu_scene::{Mesh, ModelUniforms};
use khora_core::renderer::api::pipeline::enums::PrimitiveTopology;
use khora_core::renderer::api::pipeline::{
    ComputePipelineSpec, LayoutKey, LayoutSpec, PipelineSpec, PrimitiveStateDescriptor,
};
use khora_core::renderer::api::resource::{
    BufferDescriptor, BufferId, BufferUsage, CameraUniformData,
};
use khora_core::renderer::api::shader::ShaderVariantKey;
use khora_core::renderer::error::{RenderError, ResourceError};
use khora_core::renderer::traits::PipelineSystem;
use khora_core::renderer::{GpuLight, GraphicsDevice};
use std::borrow::Cow;

/// The cache label of the Forward+ group-3 lighting layout.
const FP_LIGHTING_LAYOUT_LABEL: &str = "forward_plus_lighting_layout";

/// The cache label of the Forward+ compute culling layout.
const FP_CULLING_LAYOUT_LABEL: &str = "forward_plus_culling_layout";

/// The most lights one frame uploads: the light buffer and its parallel
/// shadow view-projection buffer hold this many entries each.
pub(super) const LIGHT_BUFFER_CAPACITY: usize = 1024;

/// Returns the group-3 (lighting) layout: every lighting input in one bind group.
///
/// The light list (0), the shared shadow atlases (1 to 3), the per-tile culling
/// results (4 to 6), the per-light shadow view-projections (7) and the IBL (8 to 11).
fn fp_lighting_layout_entries() -> Vec<khora_core::renderer::api::command::BindGroupLayoutEntry> {
    use khora_core::renderer::api::command::{BindGroupLayoutEntry, BufferBindingType};
    use khora_core::renderer::api::util::ShaderStageFlags;
    let mut entries: Vec<BindGroupLayoutEntry> = vec![BindGroupLayoutEntry::buffer(
        g3::LIGHTS,
        ShaderStageFlags::FRAGMENT,
        BufferBindingType::Storage { read_only: true },
        false,
        None,
    )];
    entries.extend(khora_core::renderer::api::shadow::bindings::shadow_bind_group_layout_entries());
    entries.extend([
        BindGroupLayoutEntry::buffer(
            g3::LIGHT_INDICES,
            ShaderStageFlags::FRAGMENT,
            BufferBindingType::Storage { read_only: true },
            false,
            None,
        ),
        BindGroupLayoutEntry::buffer(
            g3::LIGHT_GRID,
            ShaderStageFlags::FRAGMENT,
            BufferBindingType::Storage { read_only: true },
            false,
            None,
        ),
        BindGroupLayoutEntry::buffer(
            g3::TILE_INFO,
            ShaderStageFlags::FRAGMENT,
            BufferBindingType::Uniform,
            false,
            None,
        ),
        BindGroupLayoutEntry::buffer(
            g3::SHADOW_VIEW_PROJS,
            ShaderStageFlags::FRAGMENT,
            BufferBindingType::Storage { read_only: true },
            false,
            None,
        ),
    ]);
    // IBL at 8..12 (irradiance cube, prefiltered cube, BRDF LUT, sampler).
    entries.extend(khora_core::renderer::api::ibl::ibl_bind_group_layout_entries(8));
    entries
}

/// Returns the compute culling pass's layout.
fn fp_culling_layout_entries() -> Vec<khora_core::renderer::api::command::BindGroupLayoutEntry> {
    use khora_core::renderer::api::command::{BindGroupLayoutEntry, BufferBindingType};
    use khora_core::renderer::api::util::ShaderStageFlags;
    vec![
        BindGroupLayoutEntry::buffer(
            0,
            ShaderStageFlags::COMPUTE,
            BufferBindingType::Uniform,
            false,
            None,
        ),
        BindGroupLayoutEntry::buffer(
            1,
            ShaderStageFlags::COMPUTE,
            BufferBindingType::Storage { read_only: true },
            false,
            None,
        ),
        BindGroupLayoutEntry::buffer(
            2,
            ShaderStageFlags::COMPUTE,
            BufferBindingType::Storage { read_only: false },
            false,
            None,
        ),
        BindGroupLayoutEntry::buffer(
            3,
            ShaderStageFlags::COMPUTE,
            BufferBindingType::Storage { read_only: false },
            false,
            None,
        ),
    ]
}

/// Returns the Forward+ render pipeline for `surface` drawn into a target of `key`.
///
/// The camera, model and material layouts are the shared ones, the lighting one the
/// lane's; group 2 resolves to the material variant's textures.
pub(super) fn render_pipeline_spec(surface: &Surface<'_>, key: TargetKey) -> PipelineSpec {
    PipelineSpec {
        label: "ForwardPlus Pipeline",
        shader: "khora::pipelines::forward_plus",
        variant: surface.variant.clone(),
        bind_group_layouts: vec![
            LayoutSpec::Named(LayoutKey::Camera),
            LayoutSpec::Named(LayoutKey::Model),
            LayoutSpec::Named(LayoutKey::Material),
            LayoutSpec::Inline {
                label: FP_LIGHTING_LAYOUT_LABEL,
                entries: Cow::Owned(fp_lighting_layout_entries()),
            },
        ],
        vertex_buffers: vec![Mesh::vertex_buffer_layout()],
        vs_entry: "vs_main",
        fs_entry: Some("fs_main"),
        primitive: PrimitiveStateDescriptor {
            topology: PrimitiveTopology::TriangleList,
            cull_mode: mesh_cull_mode(surface.double_sided, surface.mirrored),
            ..Default::default()
        },
        depth_stencil: scene_depth_state(key, surface.blend),
        color_targets: scene_color_targets(key, surface.blend),
        multisample: scene_multisample(key),
    }
}

/// Returns the compute pipeline of the Forward+ light culling.
fn culling_pipeline_spec() -> ComputePipelineSpec {
    ComputePipelineSpec {
        label: "Forward+ Culling Pipeline",
        shader: "khora::pipelines::light_culling",
        variant: ShaderVariantKey::empty(),
        bind_group_layouts: vec![LayoutSpec::Inline {
            label: FP_CULLING_LAYOUT_LABEL,
            entries: Cow::Owned(fp_culling_layout_entries()),
        }],
        entry_point: "cs_main",
    }
}

impl ForwardPlusGpuResources {
    /// Builds the layouts, the culling pipeline, the light buffers and the rings.
    ///
    /// The light lists are sized from the target, so the first frame builds them
    /// ([`ensure_tile_buffers`](Self::ensure_tile_buffers)). On a failure, gives
    /// back what was already built.
    pub(super) fn build(
        device: &dyn GraphicsDevice,
        pipelines: &dyn PipelineSystem,
    ) -> Result<Self, RenderError> {
        // The camera, model and material layouts are shared with the other lit
        // lanes; the lighting and culling ones are the lane's.
        let variant = ShaderVariantKey::empty();
        let camera_layout = pipelines.layout(device, LayoutKey::Camera, &variant)?;
        let material_layout = pipelines.layout(device, LayoutKey::Material, &variant)?;
        let model_layout = pipelines.layout(device, LayoutKey::Model, &variant)?;
        let lighting_layout = pipelines.inline_layout(
            device,
            FP_LIGHTING_LAYOUT_LABEL,
            &fp_lighting_layout_entries(),
        )?;
        let culling_layout = pipelines.inline_layout(
            device,
            FP_CULLING_LAYOUT_LABEL,
            &fp_culling_layout_entries(),
        )?;
        let culling_pipeline = pipelines.compute_pipeline(device, &culling_pipeline_spec())?;

        let buffer = |label: &'static str, size: usize, usage: BufferUsage| BufferDescriptor {
            label: Some(Cow::Borrowed(label)),
            size: size as u64,
            usage: usage | BufferUsage::COPY_DST,
            mapped_at_creation: false,
        };
        let buffers = create_buffers(
            device,
            [
                buffer(
                    "Forward+ Light Buffer",
                    LIGHT_BUFFER_CAPACITY * std::mem::size_of::<GpuLight>(),
                    BufferUsage::STORAGE,
                ),
                buffer("Forward+ Tile Info", 256, BufferUsage::UNIFORM),
                // One matrix per light, indexed as the light buffer is.
                buffer(
                    "Forward+ Shadow ViewProj Buffer",
                    LIGHT_BUFFER_CAPACITY * std::mem::size_of::<[[f32; 4]; 4]>(),
                    BufferUsage::STORAGE,
                ),
                buffer("Forward+ Culling Uniforms", 256, BufferUsage::UNIFORM),
            ],
        )
        .map_err(RenderError::ResourceError)?;
        let camera_ring = match UniformRingBuffer::new(
            device,
            camera_layout,
            0,
            std::mem::size_of::<CameraUniformData>() as u64,
            "Forward+ Camera Ring",
        ) {
            Ok(ring) => ring,
            Err(error) => {
                destroy_buffers(device, &buffers);
                return Err(RenderError::ResourceError(error));
            }
        };
        let model_ring = match DynamicUniformRingBuffer::new(
            device,
            model_layout,
            0,
            std::mem::size_of::<ModelUniforms>() as u32,
            DEFAULT_MAX_ELEMENTS,
            MIN_UNIFORM_ALIGNMENT,
            "Forward+ Model Ring",
        ) {
            Ok(ring) => ring,
            Err(error) => {
                camera_ring.destroy(device);
                destroy_buffers(device, &buffers);
                return Err(RenderError::ResourceError(error));
            }
        };
        let [light_buffer, tile_info_buffer, shadow_view_projs_buffer, culling_uniforms_buffer] =
            buffers;
        Ok(Self {
            light_buffer,
            tile_info_buffer,
            culling_uniforms_buffer,
            shadow_view_projs_buffer,
            camera_layout,
            model_layout,
            material_layout,
            lighting_layout,
            culling_layout,
            camera_ring,
            model_ring,
            culling_pipeline,
            render_pipeline: None,
            tile_lists: None,
        })
    }

    /// Gives every buffer, ring and bind group back to the device.
    ///
    /// The layouts and pipelines belong to the pipeline system.
    pub(super) fn destroy(self, device: &dyn GraphicsDevice) {
        self.camera_ring.destroy(device);
        self.model_ring.destroy(device);
        if let Some(lists) = self.tile_lists {
            lists.destroy(device);
        }
        destroy_buffers(
            device,
            &[
                self.light_buffer,
                self.culling_uniforms_buffer,
                self.shadow_view_projs_buffer,
                self.tile_info_buffer,
            ],
        );
    }
}

/// Creates the `wanted` buffers, in order.
///
/// # Errors
///
/// Returns the [`ResourceError`] of the first buffer refused; the ones made before
/// it are given back.
pub(super) fn create_buffers<const N: usize>(
    device: &dyn GraphicsDevice,
    wanted: [BufferDescriptor<'_>; N],
) -> Result<[BufferId; N], ResourceError> {
    let mut made = [BufferId(0); N];
    for (index, descriptor) in wanted.iter().enumerate() {
        made[index] = device
            .create_buffer(descriptor)
            .inspect_err(|_| destroy_buffers(device, &made[..index]))?;
    }
    Ok(made)
}

/// Gives `buffers` back to the device.
pub(super) fn destroy_buffers(device: &dyn GraphicsDevice, buffers: &[BufferId]) {
    for buffer in buffers {
        if let Err(error) = device.destroy_buffer(*buffer) {
            log::warn!("Forward+: a buffer could not be destroyed: {error:?}");
        }
    }
}
