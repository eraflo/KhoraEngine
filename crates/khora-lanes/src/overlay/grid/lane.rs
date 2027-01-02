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

//! The grid family's lane: the infinite editor ground grid, drawn over the scene.

use std::time::Duration;

use khora_core::agent::gorna::StrategyId;
use khora_core::gpu::GpuSetup;
use khora_core::lane::cost::{Cost, PerDevice};
use khora_core::lane::io::{Target, TargetKey};
use khora_core::lane::level::{Impact, Level};
use khora_core::lane::LaneError;
use khora_core::lane::{Lane, LaneReport};
use khora_core::renderer::api::command::{LoadOp, RenderPassDescriptor};
use khora_core::renderer::api::pipeline::{
    LayoutKey, LayoutSpec, PipelineSpec, PrimitiveStateDescriptor, PrimitiveTopology,
    RenderPipelineId,
};
use khora_core::renderer::api::resource::{CameraUniformData, TextureViewId};
use khora_core::renderer::api::shader::ShaderVariantKey;
use khora_core::renderer::traits::{CommandEncoder, RenderPassError};
use khora_data::render::{GridView, RenderWorld};
use khora_macros::LaneInputs;

use super::GridOutputs;
use crate::render::recording::{scene_color, scene_depth};
use crate::render::util::target_state::{
    occluded_depth_state, scene_color_targets, scene_multisample,
};
use crate::render::util::{Block, TargetPipeline};

/// What recording the grid's two triangles costs on the host.
const RECORD_CPU: Duration = Duration::from_micros(15);
/// What shading one pixel of the grid costs on the device.
const PIXEL_GPU_SECS: f64 = 1e-10;

/// The lane's one level: its camera block is the memory it holds.
const LEVEL: Level = Level {
    id: StrategyId::Balanced,
    name: "grid",
    impact: Impact::None,
    memory: PerDevice {
        cpu: 0,
        gpu: std::mem::size_of::<CameraUniformData>() as u64,
        npu: 0,
        other: 0,
    },
};

/// A lane that draws the infinite ground grid over the scene, occluded by closer geometry.
///
/// One level. It draws only when the host enabled the [`GridView`] it
/// publishes, the world has a camera and the target has depth.
#[derive(Debug)]
pub struct GridLane {
    levels: [Level; 1],
    /// What it built on the device; `None` before the first prepare and after shutdown.
    gpu: Option<GridGpu>,
}

impl Default for GridLane {
    fn default() -> Self {
        Self {
            levels: [LEVEL],
            gpu: None,
        }
    }
}

impl Lane for GridLane {
    type Family = super::GridFamily;
    type Inputs<'f> = GridInputs<'f>;

    fn levels(&self) -> &[Level] {
        &self.levels
    }

    /// Prices two triangles on the host and every pixel of the target on the
    /// device; a grid that draws nothing costs no time.
    fn cost(&self, _level: usize, inputs: &GridInputs<'_>) -> Cost {
        let draws = inputs.grid.0.enabled
            && !inputs.render_world.views.is_empty()
            && inputs.target.depth.is_some();
        let size = inputs.target.size;
        let pixels = f64::from(size.width) * f64::from(size.height);
        let time = if draws {
            PerDevice {
                cpu: RECORD_CPU,
                gpu: Duration::from_secs_f64(pixels * PIXEL_GPU_SECS),
                ..PerDevice::default()
            }
        } else {
            PerDevice::default()
        };
        Cost {
            time,
            memory: self.levels[0].memory,
            ..Cost::default()
        }
    }

    /// Builds the camera block once, and a pipeline for the target's formats;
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
        let built = match &mut self.gpu {
            Some(built) => built,
            empty => {
                let layout = pipelines
                    .layout(device, LayoutKey::Camera, &ShaderVariantKey::empty())
                    .map_err(|error| LaneError::InitializationFailed(Box::new(error)))?;
                let camera = Block::camera(device, layout, "grid_camera")
                    .map_err(|error| LaneError::InitializationFailed(Box::new(error)))?;
                empty.insert(GridGpu {
                    camera,
                    pipeline: TargetPipeline::default(),
                })
            }
        };
        self.levels[0].memory.gpu = built.camera.size;
        let wanted = key.filter(|key| key.depth.is_some());
        built
            .pipeline
            .retarget(device, pipelines, wanted, grid_pipeline_spec)
            .map_err(|error| LaneError::InitializationFailed(Box::new(error)))
    }

    /// Draws the grid when the host enabled it, the world has a camera and
    /// the target has depth; otherwise the pass stays empty.
    fn record(
        &mut self,
        _level: usize,
        inputs: &mut GridInputs<'_>,
        out: &mut GridOutputs<'_>,
    ) -> Result<LaneReport, LaneError> {
        let built = self.gpu.as_ref().ok_or(LaneError::NotInitialized)?;
        let done = LaneReport {
            done: 1.0,
            stalled: false,
            message: None,
        };
        if !inputs.grid.0.enabled {
            return Ok(done);
        }
        let Some(view) = inputs.render_world.views.first() else {
            return Ok(done);
        };
        let (Some(depth), Some(pipeline)) = (inputs.target.depth, built.pipeline.get()) else {
            return Ok(done);
        };
        built
            .camera
            .write_camera(out.pass.device(), view)
            .map_err(|error| LaneError::ExecutionFailed(Box::new(error)))?;
        draw_grid(
            out.pass.encoder(),
            inputs.target.color,
            depth,
            pipeline,
            built,
        )?;
        Ok(done)
    }

    fn shutdown(&mut self, gpu: &mut GpuSetup<'_>) {
        if let (Some(built), Some(device)) = (self.gpu.take(), gpu.device()) {
            built.camera.destroy(device);
        }
    }
}

/// What the grid builds on the device.
#[derive(Debug)]
struct GridGpu {
    camera: Block,
    /// None for a target without depth, which the grid cannot test against.
    pipeline: TargetPipeline,
}

/// What the grid lane reads each frame: whether the host shows the grid, the
/// camera it is seen from, and the target it is drawn into.
#[derive(LaneInputs)]
pub struct GridInputs<'f> {
    /// The host's grid switch.
    #[bus]
    pub grid: &'f GridView,
    /// The frame's views; the first is the camera the grid is seen from.
    #[bus]
    pub render_world: &'f RenderWorld,
    /// The frame's colour and depth attachments.
    #[frame]
    pub target: Target,
}

/// Returns the grid's pipeline for a target of `key`'s formats.
///
/// Alpha-blended, so the antialiased lines fade against the scene, and occluded by it.
fn grid_pipeline_spec(key: TargetKey) -> PipelineSpec {
    PipelineSpec {
        label: "Grid Pipeline",
        shader: "khora::pipelines::grid",
        variant: ShaderVariantKey::empty(),
        bind_group_layouts: vec![LayoutSpec::Named(LayoutKey::Camera)],
        vertex_buffers: vec![],
        vs_entry: "vs_main",
        fs_entry: Some("fs_main"),
        primitive: PrimitiveStateDescriptor {
            topology: PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        // The fragment shader writes `@builtin(frag_depth)`: closer geometry
        // occludes each pixel of the ground.
        depth_stencil: occluded_depth_state(key),
        color_targets: scene_color_targets(key, true),
        multisample: scene_multisample(key),
    }
}

/// Records the grid pass, keeping the scene's colour and depth.
///
/// # Errors
///
/// The [`RenderPassError`] of a pass the encoder refuses; nothing is recorded.
fn draw_grid(
    encoder: &mut dyn CommandEncoder,
    color: TextureViewId,
    depth: TextureViewId,
    pipeline: RenderPipelineId,
    built: &GridGpu,
) -> Result<(), RenderPassError> {
    let pass_desc = RenderPassDescriptor {
        label: Some("Grid Overlay Pass"),
        color_attachments: &[scene_color(&color, LoadOp::Load)],
        depth_stencil_attachment: Some(scene_depth(&depth, LoadOp::Load)),
    };
    let mut pass = encoder.begin_render_pass(&pass_desc)?;
    pass.set_pipeline(&pipeline);
    pass.set_bind_group(0, &built.camera.bind_group, &[]);
    // Fullscreen triangle pair — the vertex shader derives positions from
    // `vertex_index` (no vertex buffer bound).
    pass.draw(0..6, 0..1);
    Ok(())
}
