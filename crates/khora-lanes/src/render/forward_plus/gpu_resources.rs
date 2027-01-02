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

//! The GPU buffers and bind groups Forward+ keeps across frames.

use super::tile_grid::{grown_tile_capacity, TileGrid};
use super::tile_lists::TileLists;
use crate::render::util::{DynamicUniformRingBuffer, UniformRingBuffer};
use khora_core::renderer::api::command::BindGroupLayoutId;
use khora_core::renderer::api::pipeline::{ComputePipelineId, RenderPipelineId};
use khora_core::renderer::api::resource::BufferId;
use khora_core::renderer::error::ResourceError;
use khora_core::renderer::{ForwardPlusTileConfig, GraphicsDevice};

/// The buffers, layouts, rings and pipelines Forward+ culls and draws with, built
/// whole.
#[derive(Debug)]
pub struct ForwardPlusGpuResources {
    /// Every light of the frame, as `GpuLight`.
    pub light_buffer: BufferId,
    /// The tile grid the fragment shader reads.
    pub tile_info_buffer: BufferId,
    /// The culling pass's parameters.
    pub culling_uniforms_buffer: BufferId,
    /// Each light's 2D shadow view-projection, indexed as `light_buffer` is.
    pub shadow_view_projs_buffer: BufferId,

    /// The group-0 (camera) layout.
    pub camera_layout: BindGroupLayoutId,
    /// The group-1 (model) layout.
    pub model_layout: BindGroupLayoutId,
    /// The group-2 (material) layout.
    pub material_layout: BindGroupLayoutId,
    /// The group-3 (lighting) layout: lights, shadows, culling results and IBL.
    pub lighting_layout: BindGroupLayoutId,
    /// The culling pass's layout.
    pub culling_layout: BindGroupLayoutId,

    /// The camera uniforms, one buffer per frame in flight.
    pub camera_ring: UniformRingBuffer,
    /// The model uniforms, one element per draw.
    pub model_ring: DynamicUniformRingBuffer,

    /// The light-culling compute pipeline.
    pub culling_pipeline: ComputePipelineId,
    /// The plain surface's render pipeline, warmed when the lane is prepared; `None`
    /// until a target is known.
    pub render_pipeline: Option<RenderPipelineId>,
    /// The light lists the culling pass fills; `None` until a frame has tiles.
    pub tile_lists: Option<TileLists>,
}

impl ForwardPlusGpuResources {
    /// Grows the light lists and the culling bind group over them to hold `grid`.
    ///
    /// A grid they already hold keeps them, and one without tiles makes none.
    ///
    /// # Errors
    ///
    /// Returns a [`ResourceError`] when the device refuses a buffer or the bind
    /// group; the previous lists stay in place.
    pub(crate) fn ensure_tile_buffers(
        &mut self,
        device: &dyn GraphicsDevice,
        config: &ForwardPlusTileConfig,
        grid: &TileGrid,
    ) -> Result<(), ResourceError> {
        let held = self.tile_lists.map_or(0, |lists| lists.tile_capacity);
        let Some(tiles) = grown_tile_capacity(held, grid.total()) else {
            return Ok(());
        };
        let grown = TileLists::build(device, self, config, tiles)?;
        // The replacement exists: only now free what it replaces.
        if let Some(old) = self.tile_lists.replace(grown) {
            old.destroy(device);
        }
        Ok(())
    }
}
