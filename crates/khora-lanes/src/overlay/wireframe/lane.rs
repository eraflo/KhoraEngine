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

//! The wireframe family's lane: every scene mesh's triangle edges, drawn over the scene.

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
    BindGroupId, BindGroupLayoutEntry, LoadOp, RenderPassDescriptor,
};
use khora_core::renderer::api::gpu_scene::{GpuMesh, Mesh, ModelUniforms};
use khora_core::renderer::api::pipeline::{
    LayoutKey, LayoutSpec, PipelineSpec, PrimitiveStateDescriptor, RenderPipelineId,
};
use khora_core::renderer::api::resource::{
    BufferId, BufferUsage, CameraUniformData, IndexFormat, TextureViewId,
};
use khora_core::renderer::api::shader::ShaderVariantKey;
use khora_core::renderer::api::util::ShaderStageFlags;
use khora_core::renderer::error::RenderError;
use khora_core::renderer::traits::{CommandEncoder, PipelineSystem, RenderPassError};
use khora_core::renderer::GraphicsDevice;
use khora_data::render::{RenderWorld, WireframeView};
use khora_data::AssetStore;
use khora_macros::LaneInputs;

use super::WireframeOutputs;
use crate::render::recording::{scene_color, scene_depth};
use crate::render::util::dynamic_uniform_ring_buffer::{
    DEFAULT_MAX_ELEMENTS, MIN_UNIFORM_ALIGNMENT,
};
use crate::render::util::target_state::{
    occluded_depth_state, scene_color_targets, scene_multisample,
};
use crate::render::util::{single_uniform_layout, Block, DynamicUniformRingBuffer, TargetPipeline};

/// The cache label of the wireframe's material layout.
const WIREFRAME_MATERIAL_LAYOUT_LABEL: &str = "wireframe_material_layout";

/// What recording and uploading one mesh's draw costs on the host.
const MESH_CPU: Duration = Duration::from_micros(2);
/// What drawing one mesh's edges costs on the device.
const MESH_GPU: Duration = Duration::from_micros(4);

/// The bytes the first build holds: the camera and material blocks, and the
/// model ring's first chunk in every frame in flight.
const BLOCK_BYTES: u64 = (std::mem::size_of::<CameraUniformData>()
    + std::mem::size_of::<WireframeMaterialUniforms>()) as u64
    + DynamicUniformRingBuffer::first_bytes(
        std::mem::size_of::<ModelUniforms>() as u32,
        DEFAULT_MAX_ELEMENTS,
        MIN_UNIFORM_ALIGNMENT,
    );

/// The line colour and width, laid out as `WireframeMaterialUniforms` in `wireframe.wgsl`.
#[repr(C, align(16))]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct WireframeMaterialUniforms {
    color: [f32; 4],
    line_width: f32,
    _padding: [f32; 3],
}

/// A lane that draws the edges of every mesh on the GPU over the scene, hidden edges occluded.
///
/// One level. It draws only when the host enabled the [`WireframeView`] it
/// publishes, the world has a camera and the target has depth. Edges are found
/// barycentrically in the fragment shader: `POLYGON_MODE_LINE` is not in
/// wgpu's downlevel baseline.
#[derive(Debug)]
pub struct WireframeLane {
    levels: [Level; 1],
    /// What it built on the device; `None` before the first prepare and after shutdown.
    gpu: Option<WireframeGpu>,
}

impl Default for WireframeLane {
    fn default() -> Self {
        Self {
            levels: [Level {
                id: StrategyId::Balanced,
                name: "wireframe",
                impact: Impact::None,
                memory: PerDevice {
                    cpu: 0,
                    gpu: BLOCK_BYTES,
                    npu: 0,
                    other: 0,
                },
            }],
            gpu: None,
        }
    }
}

impl Lane for WireframeLane {
    type Family = super::WireframeFamily;
    type Inputs<'f> = WireframeInputs<'f>;

    fn levels(&self) -> &[Level] {
        &self.levels
    }

    /// Prices one draw per mesh on the GPU; a wireframe that draws nothing
    /// costs no time.
    fn cost(&self, _level: usize, inputs: &WireframeInputs<'_>) -> Cost {
        let draws = inputs.wireframe.0.enabled
            && !inputs.render_world.views.is_empty()
            && inputs.target.depth.is_some();
        let store = inputs.assets.store::<GpuMesh>();
        let uploaded = store.read().map_or(0, |meshes| {
            inputs
                .render_world
                .meshes
                .iter()
                .filter(|mesh| meshes.get(&mesh.mesh).is_some())
                .count()
        }) as u32
            * u32::from(draws);
        Cost {
            time: PerDevice {
                cpu: MESH_CPU * uploaded,
                gpu: MESH_GPU * uploaded,
                ..PerDevice::default()
            },
            memory: self.levels[0].memory,
            ..Cost::default()
        }
    }

    /// Builds the camera and material blocks and the model ring once, and a
    /// pipeline for the target's formats; none for a target without depth.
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
        let built = match &mut self.gpu {
            Some(built) => built,
            empty => empty.insert(
                build_wireframe_gpu(device, pipelines)
                    .map_err(|error| LaneError::InitializationFailed(Box::new(error)))?,
            ),
        };
        self.levels[0].memory.gpu = built.bytes();
        let wanted = key.filter(|key| key.depth.is_some());
        built
            .pipeline
            .retarget(device, pipelines, wanted, wireframe_pipeline_spec)
            .map_err(|error| LaneError::InitializationFailed(Box::new(error)))
    }

    /// Draws the edges of every mesh already on the GPU, or leaves the pass
    /// empty when the wireframe draws nothing.
    fn record(
        &mut self,
        _level: usize,
        inputs: &mut WireframeInputs<'_>,
        out: &mut WireframeOutputs<'_>,
    ) -> Result<LaneReport, LaneError> {
        let built = self.gpu.as_mut().ok_or(LaneError::NotInitialized)?;
        let done = LaneReport {
            done: 1.0,
            stalled: false,
            message: None,
        };
        let config = &inputs.wireframe.0;
        if !config.enabled {
            return Ok(done);
        }
        let Some(view) = inputs.render_world.views.first() else {
            return Ok(done);
        };
        let (Some(depth), Some(pipeline)) = (inputs.target.depth, built.pipeline.get()) else {
            return Ok(done);
        };

        let device = out.pass.device();
        let failed = |error| LaneError::ExecutionFailed(Box::new(error));
        built.camera.write_camera(device, view).map_err(failed)?;
        let material = WireframeMaterialUniforms {
            color: [
                config.line_color.r,
                config.line_color.g,
                config.line_color.b,
                config.line_color.a,
            ],
            line_width: config.line_width,
            _padding: [0.0; 3],
        };
        device
            .write_buffer(built.material.buffer, 0, bytemuck::bytes_of(&material))
            .map_err(failed)?;

        let store = inputs.assets.store::<GpuMesh>();
        let meshes = store.read().map_err(|_| LaneError::LockPoisoned {
            context: "the GPU meshes",
        })?;
        built.model_ring.advance();
        let draws = push_models(built, device, inputs.render_world, &meshes);
        drop(meshes);
        // The ring may have grown before a push was refused: the level
        // quotes what it holds either way.
        self.levels[0].memory.gpu = built.bytes();
        let draws = draws.map_err(failed)?;
        if draws.is_empty() {
            return Ok(done);
        }
        draw_wireframe(
            out.pass.encoder(),
            inputs.target.color,
            depth,
            pipeline,
            built,
            &draws,
        )?;
        Ok(done)
    }

    fn shutdown(&mut self, gpu: &mut GpuSetup<'_>) {
        if let (Some(built), Some(device)) = (self.gpu.take(), gpu.device()) {
            built.destroy(device);
        }
        self.levels[0].memory.gpu = BLOCK_BYTES;
    }
}

/// What the wireframe builds on the device.
#[derive(Debug)]
struct WireframeGpu {
    camera: Block,
    material: Block,
    /// Per-mesh model transforms: one buffer, a dynamic offset per draw.
    model_ring: DynamicUniformRingBuffer,
    /// None for a target without depth, which the wireframe cannot test against.
    pipeline: TargetPipeline,
}

impl WireframeGpu {
    /// Returns the bytes its buffers hold.
    fn bytes(&self) -> u64 {
        self.camera.size + self.material.size + self.model_ring.bytes()
    }

    fn destroy(self, device: &dyn GraphicsDevice) {
        self.camera.destroy(device);
        self.material.destroy(device);
        self.model_ring.destroy(device);
    }
}

/// One mesh's draw: its model offset and bind group, and its buffers.
struct Draw {
    offset: u32,
    model: BindGroupId,
    vertex: BufferId,
    index: BufferId,
    format: IndexFormat,
    count: u32,
}

/// What the wireframe lane reads each frame: the host's settings, the meshes
/// and camera, the target and the meshes on the GPU.
#[derive(LaneInputs)]
pub struct WireframeInputs<'f> {
    /// The host's wireframe switch, colour and width.
    #[bus]
    pub wireframe: &'f WireframeView,
    /// The frame's meshes and views; the first view is the camera.
    #[bus]
    pub render_world: &'f RenderWorld,
    /// The frame's colour and depth attachments.
    #[frame]
    pub target: Target,
    /// The store holding the meshes on the GPU.
    #[resource]
    pub assets: &'f AssetStore,
}

/// Pushes the model of every mesh on the GPU into the ring, in the world's
/// order, and returns their draws.
fn push_models(
    built: &mut WireframeGpu,
    device: &dyn GraphicsDevice,
    render_world: &RenderWorld,
    meshes: &khora_data::assets::Assets<GpuMesh>,
) -> Result<Vec<Draw>, khora_core::renderer::error::ResourceError> {
    let mut draws = Vec::with_capacity(render_world.meshes.len());
    for extracted in &render_world.meshes {
        let Some(gpu_mesh) = meshes.get(&extracted.mesh) else {
            continue;
        };
        let model = extracted.transform.to_matrix();
        // The wireframe reads no normal: a degenerate transform still draws.
        let uniforms = ModelUniforms::from_model(model).unwrap_or(ModelUniforms {
            model_matrix: model.to_cols_array_2d(),
            normal_matrix: model.to_cols_array_2d(),
        });
        let offset = built
            .model_ring
            .push(device, bytemuck::bytes_of(&uniforms))?;
        draws.push(Draw {
            offset,
            // The chunk the push landed in: a ring that grew mid-frame binds
            // the earlier draws through their own chunk.
            model: *built.model_ring.current_bind_group(),
            vertex: gpu_mesh.vertex_buffer,
            index: gpu_mesh.index_buffer,
            format: gpu_mesh.index_format,
            count: gpu_mesh.index_count,
        });
    }
    Ok(draws)
}

/// Builds the camera and material blocks and the model ring.
///
/// A refusal halfway gives back what came before it.
fn build_wireframe_gpu(
    device: &dyn GraphicsDevice,
    pipelines: &dyn PipelineSystem,
) -> Result<WireframeGpu, RenderError> {
    // Layouts belong to the PipelineSystem, which caches them.
    let variant = ShaderVariantKey::empty();
    let camera_layout = pipelines.layout(device, LayoutKey::Camera, &variant)?;
    let material_layout = pipelines.inline_layout(
        device,
        WIREFRAME_MATERIAL_LAYOUT_LABEL,
        &material_layout_entries(),
    )?;
    let model_layout = pipelines.layout(device, LayoutKey::Model, &variant)?;

    let camera = Block::camera(device, camera_layout, "wireframe_camera")
        .map_err(RenderError::ResourceError)?;
    let material = match Block::new(
        device,
        material_layout,
        std::mem::size_of::<WireframeMaterialUniforms>() as u64,
        BufferUsage::UNIFORM,
        "wireframe_material",
    ) {
        Ok(material) => material,
        Err(error) => {
            camera.destroy(device);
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
        "Wireframe Model Ring",
    ) {
        Ok(ring) => ring,
        Err(error) => {
            material.destroy(device);
            camera.destroy(device);
            return Err(RenderError::ResourceError(error));
        }
    };
    Ok(WireframeGpu {
        camera,
        material,
        model_ring,
        pipeline: TargetPipeline::default(),
    })
}

/// Returns the group-2 (material) layout: one uniform buffer, fragment stage only.
fn material_layout_entries() -> Vec<BindGroupLayoutEntry> {
    single_uniform_layout(ShaderStageFlags::FRAGMENT, false)
}

/// Returns the wireframe's pipeline for a target of `key`'s formats.
///
/// The mesh position alone, alpha-blended and occluded by the scene.
fn wireframe_pipeline_spec(key: TargetKey) -> PipelineSpec {
    PipelineSpec {
        label: "Wireframe Pipeline",
        shader: "khora::pipelines::wireframe",
        variant: ShaderVariantKey::empty(),
        bind_group_layouts: vec![
            LayoutSpec::Named(LayoutKey::Camera),
            LayoutSpec::Named(LayoutKey::Model),
            LayoutSpec::Inline {
                label: WIREFRAME_MATERIAL_LAYOUT_LABEL,
                entries: Cow::Owned(material_layout_entries()),
            },
        ],
        vertex_buffers: vec![Mesh::position_layout()],
        vs_entry: "vs_main",
        fs_entry: Some("fs_main"),
        primitive: PrimitiveStateDescriptor::default(),
        depth_stencil: occluded_depth_state(key),
        color_targets: scene_color_targets(key, true),
        multisample: scene_multisample(key),
    }
}

/// Records the wireframe pass, keeping the scene's colour and depth.
///
/// # Errors
///
/// The [`RenderPassError`] of a pass the encoder refuses; nothing is recorded.
fn draw_wireframe(
    encoder: &mut dyn CommandEncoder,
    color: TextureViewId,
    depth: TextureViewId,
    pipeline: RenderPipelineId,
    built: &WireframeGpu,
    draws: &[Draw],
) -> Result<(), RenderPassError> {
    let pass_desc = RenderPassDescriptor {
        label: Some("Wireframe Overlay Pass"),
        color_attachments: &[scene_color(&color, LoadOp::Load)],
        depth_stencil_attachment: Some(scene_depth(&depth, LoadOp::Load)),
    };
    let mut pass = encoder.begin_render_pass(&pass_desc)?;
    pass.set_pipeline(&pipeline);
    pass.set_bind_group(0, &built.camera.bind_group, &[]);
    pass.set_bind_group(2, &built.material.bind_group, &[]);
    for draw in draws {
        pass.set_bind_group(1, &draw.model, &[draw.offset]);
        pass.set_vertex_buffer(0, &draw.vertex, 0);
        pass.set_index_buffer(&draw.index, 0, draw.format);
        pass.draw_indexed(0..draw.count, 0, 0..1);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wireframe_material_uniforms_is_std140_sized() {
        assert_eq!(std::mem::size_of::<WireframeMaterialUniforms>(), 32);
        assert_eq!(std::mem::align_of::<WireframeMaterialUniforms>(), 16);
    }
}
