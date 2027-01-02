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

//! The skybox family's lane: the IBL environment cube, painted behind the scene.
//!
//! Its pass sits between the opaque and the blended draws. See the book:
//! concepts/rendering.md, "Transparency, and the order it needs".

use std::borrow::Cow;
use std::time::Duration;

use khora_core::agent::gorna::StrategyId;
use khora_core::gpu::GpuSetup;
use khora_core::lane::cost::{Cost, PerDevice};
use khora_core::lane::io::{Target, TargetKey};
use khora_core::lane::level::{Impact, Level};
use khora_core::lane::LaneError;
use khora_core::lane::{Lane, LaneReport};
use khora_core::renderer::api::command::{
    BindGroupDescriptor, BindGroupEntry, BindGroupId, BindGroupLayoutEntry, BindGroupLayoutId,
    BindingResource, LoadOp, RenderPassDescriptor,
};
use khora_core::renderer::api::ibl::IblGpuBindings;
use khora_core::renderer::api::pipeline::{
    LayoutSpec, PipelineSpec, PrimitiveStateDescriptor, PrimitiveTopology, RenderPipelineId,
};
use khora_core::renderer::api::resource::{BufferUsage, TextureViewId};
use khora_core::renderer::api::shader::ShaderVariantKey;
use khora_core::renderer::api::util::ShaderStageFlags;
use khora_core::renderer::error::{RenderError, ResourceError};
use khora_core::renderer::traits::{CommandEncoder, PipelineSystem, RenderPassError};
use khora_core::renderer::GraphicsDevice;
use khora_data::render::RenderWorld;
use khora_data::IblBaker;
use khora_macros::LaneInputs;

use super::{SkyboxFamily, SkyboxOutputs};
use crate::render::recording::{scene_color, scene_depth};
use crate::render::util::kept_bind_groups::KeptBindGroups;
use crate::render::util::target_state::{
    occluded_depth_state, scene_color_targets, scene_multisample,
};
use crate::render::util::{single_uniform_layout, Block, TargetPipeline};

/// The cache label of the group-0 (inverse view-projection and camera) layout.
const SKY_UNIFORM_LAYOUT_LABEL: &str = "skybox_uniform_layout";
/// The cache label of the group-1 (environment cube and sampler) layout.
const SKY_ENV_LAYOUT_LABEL: &str = "skybox_env_layout";

/// The lane's one level: the uniform block is the memory it holds.
const LEVELS: [Level; 1] = [Level {
    id: StrategyId::Balanced,
    name: "skybox",
    impact: Impact::None,
    memory: PerDevice {
        cpu: 0,
        gpu: std::mem::size_of::<SkyUniforms>() as u64,
        npu: 0,
        other: 0,
    },
}];

/// What recording the one triangle costs on the host, whatever the target.
const RECORD_CPU: Duration = Duration::from_micros(20);
/// What painting one pixel of sky costs on the device.
const PIXEL_GPU_SECS: f64 = 5e-11;

/// The sky's uniform block, laid out as `SkyUniforms` in `skybox.wgsl`.
///
/// The inverse view-projection gives each pixel its world-space view ray;
/// `camera_pos` is the ray's origin.
#[repr(C, align(16))]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SkyUniforms {
    inv_view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
}

/// A lane that paints the environment cube where the opaque geometry left the far plane.
///
/// One level. The visible sky is the environment the lit surfaces reflect.
#[derive(Debug, Default)]
pub struct SkyboxLane {
    /// What it built on the device; `None` before the first prepare and after shutdown.
    gpu: Option<SkyGpu>,
}

impl Lane for SkyboxLane {
    type Family = SkyboxFamily;
    type Inputs<'f> = SkyboxInputs<'f>;

    fn levels(&self) -> &[Level] {
        &LEVELS
    }

    /// Prices one triangle on the host and a depth test of every pixel of the
    /// target on the device.
    fn cost(&self, _level: usize, inputs: &SkyboxInputs<'_>) -> Cost {
        let size = inputs.target.size;
        let pixels = f64::from(size.width) * f64::from(size.height);
        Cost {
            time: PerDevice {
                cpu: RECORD_CPU,
                gpu: Duration::from_secs_f64(pixels * PIXEL_GPU_SECS),
                ..PerDevice::default()
            },
            memory: LEVELS[0].memory,
            ..Cost::default()
        }
    }

    /// Builds the uniform block once, and a pipeline for the target's formats;
    /// none for a target without depth.
    fn prepare(
        &mut self,
        _level: usize,
        gpu: &mut GpuSetup<'_>,
        key: Option<TargetKey>,
    ) -> Result<(), LaneError> {
        let device = gpu.device().ok_or(LaneError::missing("GraphicsDevice"))?;
        let pipelines = gpu
            .pipelines()
            .ok_or(LaneError::missing("PipelineSystem"))?;
        let sky = match &mut self.gpu {
            Some(sky) => sky,
            empty => empty.insert(
                build_sky_gpu(device, pipelines)
                    .map_err(|error| LaneError::InitializationFailed(Box::new(error)))?,
            ),
        };
        let wanted = key.filter(|key| key.depth.is_some());
        sky.pipeline
            .retarget(device, pipelines, wanted, skybox_pipeline_spec)
            .map_err(|error| LaneError::InitializationFailed(Box::new(error)))
    }

    /// Paints the sky, or leaves the pass empty without a baked cube, a camera
    /// whose view-projection inverts, or a target with depth.
    fn record(
        &mut self,
        _level: usize,
        inputs: &mut SkyboxInputs<'_>,
        out: &mut SkyboxOutputs<'_>,
    ) -> Result<LaneReport, LaneError> {
        let sky = self.gpu.as_mut().ok_or(LaneError::NotInitialized)?;
        let done = LaneReport {
            done: 1.0,
            stalled: false,
            message: None,
        };
        let Some(ibl) = inputs.ibl.bindings() else {
            return Ok(done);
        };
        let Some(view) = inputs.render_world.views.first() else {
            return Ok(done);
        };
        let (Some(depth), Some(pipeline)) = (inputs.target.depth, sky.pipeline.get()) else {
            return Ok(done);
        };
        // The fragment reconstructs its world ray from the inverse
        // view-projection: a camera without one sees no sky.
        let Some(inv_view_proj) = view.view_proj.inverse() else {
            return Ok(done);
        };

        let device = out.pass.device();
        let env_bind_group = sky
            .env_bind_group(device, &ibl)
            .map_err(|error| LaneError::ExecutionFailed(Box::new(error)))?;
        let uniforms = SkyUniforms {
            inv_view_proj: inv_view_proj.to_cols_array_2d(),
            camera_pos: [view.position.x, view.position.y, view.position.z, 1.0],
        };
        device
            .write_buffer(sky.uniforms.buffer, 0, bytemuck::bytes_of(&uniforms))
            .map_err(|error| LaneError::ExecutionFailed(Box::new(error)))?;
        draw_sky(
            out.pass.encoder(),
            inputs.target.color,
            depth,
            pipeline,
            sky.uniforms.bind_group,
            env_bind_group,
        )?;
        Ok(done)
    }

    fn shutdown(&mut self, gpu: &mut GpuSetup<'_>) {
        if let (Some(sky), Some(device)) = (self.gpu.take(), gpu.device()) {
            sky.destroy(device);
        }
    }
}

/// What the skybox builds on the device.
#[derive(Debug)]
struct SkyGpu {
    /// The group-1 layout the env bind group is made with.
    env_layout: BindGroupLayoutId,
    /// The group-0 uniform block, holding one [`SkyUniforms`].
    uniforms: Block,
    /// None for a target without depth, which the sky cannot test against.
    pipeline: TargetPipeline,
    /// The one env-cube bind group, keyed by the cube view it binds.
    env_bind_groups: KeptBindGroups<TextureViewId>,
}

impl SkyGpu {
    /// Returns the bind group over `ibl`'s environment cube, kept while the cube stays
    /// the same.
    ///
    /// A new cube destroys the previous group: its cube belongs to a replaced bake.
    fn env_bind_group(
        &mut self,
        device: &dyn GraphicsDevice,
        ibl: &IblGpuBindings,
    ) -> Result<BindGroupId, ResourceError> {
        let layout = self.env_layout;
        self.env_bind_groups.get(ibl.env_cube, device, || {
            device.create_bind_group(&BindGroupDescriptor {
                label: Some("skybox_env_bg"),
                layout,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(ibl.env_cube),
                        _phantom: std::marker::PhantomData,
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::Sampler(ibl.sampler),
                        _phantom: std::marker::PhantomData,
                    },
                ],
            })
        })
    }

    /// Gives back what the lane built.
    ///
    /// The pipeline and the layouts are the `PipelineSystem`'s, so they stay.
    fn destroy(mut self, device: &dyn GraphicsDevice) {
        self.env_bind_groups.destroy(device);
        self.uniforms.destroy(device);
    }
}

/// What the skybox lane reads each frame: the camera, the target it paints
/// and the environment the IBL bake published.
#[derive(LaneInputs)]
pub struct SkyboxInputs<'f> {
    /// The frame's views; the first is the camera the sky is seen from.
    #[bus]
    pub render_world: &'f RenderWorld,
    /// The frame's colour and depth attachments.
    #[frame]
    pub target: Target,
    /// The bake whose environment cube the sky samples.
    #[resource]
    pub ibl: &'f IblBaker,
}

/// Builds the layouts and the uniform block.
fn build_sky_gpu(
    device: &dyn GraphicsDevice,
    pipelines: &dyn PipelineSystem,
) -> Result<SkyGpu, RenderError> {
    // Layouts belong to the PipelineSystem, which caches them.
    let uniform_layout =
        pipelines.inline_layout(device, SKY_UNIFORM_LAYOUT_LABEL, &uniform_layout_entries())?;
    let env_layout =
        pipelines.inline_layout(device, SKY_ENV_LAYOUT_LABEL, &env_layout_entries())?;
    let uniforms = Block::new(
        device,
        uniform_layout,
        std::mem::size_of::<SkyUniforms>() as u64,
        BufferUsage::UNIFORM,
        "skybox_uniform",
    )
    .map_err(RenderError::ResourceError)?;
    Ok(SkyGpu {
        env_layout,
        uniforms,
        pipeline: TargetPipeline::default(),
        env_bind_groups: KeptBindGroups::new(1),
    })
}

/// Returns the group-0 layout: one uniform buffer, seen by the fragment stage only.
fn uniform_layout_entries() -> Vec<BindGroupLayoutEntry> {
    single_uniform_layout(ShaderStageFlags::FRAGMENT, false)
}

/// Returns the group-1 layout: environment cube at 0, filtering sampler at 1.
fn env_layout_entries() -> Vec<BindGroupLayoutEntry> {
    use khora_core::renderer::api::command::{
        BindingType, SamplerBindingType, TextureSampleType, TextureViewDimension,
    };
    vec![
        BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStageFlags::FRAGMENT,
            ty: BindingType::Texture {
                sample_type: TextureSampleType::Float { filterable: true },
                view_dimension: TextureViewDimension::Cube,
                multisampled: false,
            },
        },
        BindGroupLayoutEntry {
            binding: 1,
            visibility: ShaderStageFlags::FRAGMENT,
            ty: BindingType::Sampler(SamplerBindingType::Filtering),
        },
    ]
}

/// Returns the skybox's pipeline for a target of `key`'s formats.
///
/// A fullscreen triangle occluded by every mesh.
fn skybox_pipeline_spec(key: TargetKey) -> PipelineSpec {
    PipelineSpec {
        label: "Skybox Pipeline",
        shader: "khora::pipelines::skybox",
        variant: ShaderVariantKey::empty(),
        bind_group_layouts: vec![
            LayoutSpec::Inline {
                label: SKY_UNIFORM_LAYOUT_LABEL,
                entries: Cow::Owned(uniform_layout_entries()),
            },
            LayoutSpec::Inline {
                label: SKY_ENV_LAYOUT_LABEL,
                entries: Cow::Owned(env_layout_entries()),
            },
        ],
        vertex_buffers: vec![],
        vs_entry: "vs_main",
        fs_entry: Some("fs_main"),
        primitive: PrimitiveStateDescriptor {
            topology: PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        // The sky is emitted at the far plane (clip z = 1): only the pixels
        // the geometry left untouched pass the test.
        depth_stencil: occluded_depth_state(key),
        color_targets: scene_color_targets(key, false),
        multisample: scene_multisample(key),
    }
}

/// Records the background pass over the scene's colour and depth.
///
/// The depth is loaded, not cleared, so the test rejects the pixels the
/// geometry already owns.
///
/// # Errors
///
/// The [`RenderPassError`] of a pass the encoder refuses; nothing is recorded.
fn draw_sky(
    encoder: &mut dyn CommandEncoder,
    color: TextureViewId,
    depth: TextureViewId,
    pipeline: RenderPipelineId,
    sky_bind_group: BindGroupId,
    env_bind_group: BindGroupId,
) -> Result<(), RenderPassError> {
    let pass_desc = RenderPassDescriptor {
        label: Some("Skybox Pass"),
        color_attachments: &[scene_color(&color, LoadOp::Load)],
        depth_stencil_attachment: Some(scene_depth(&depth, LoadOp::Load)),
    };

    let mut pass = encoder.begin_render_pass(&pass_desc)?;
    pass.set_pipeline(&pipeline);
    pass.set_bind_group(0, &sky_bind_group, &[]);
    pass.set_bind_group(1, &env_bind_group, &[]);
    // Fullscreen triangle — the vertex shader derives positions from
    // `vertex_index` (no vertex buffer bound).
    pass.draw(0..3, 0..1);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sky_uniforms_are_std140_sized() {
        // mat4 (64) + vec4 (16) = 80 bytes, 16-aligned.
        assert_eq!(std::mem::size_of::<SkyUniforms>(), 80);
        assert_eq!(std::mem::align_of::<SkyUniforms>(), 16);
    }
}
