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

//! The Forward+ light lists: what the culling shader indexes, how they
//! follow the target's tile grid, and allocations that fail half-way.

mod tile_buffers;
mod tile_grid_edges;

use super::tile_grid::TileGrid;
use super::ForwardPlusGpuResources;
use khora_core::math::Extent2D;
use khora_core::renderer::api::command::{BindGroupId, BindGroupLayoutId};
use khora_core::renderer::api::resource::BufferId;
use khora_core::renderer::{ForwardPlusTileConfig, TileSize};
use khora_testkit::{FakeGpu, GpuKind};

/// Ids far above anything the GPU of a test hands out.
const CULLING_LAYOUT: BindGroupLayoutId = BindGroupLayoutId(1_000_001);
const CULLING_UNIFORMS: BufferId = BufferId(1_000_002);
const LIGHTS: BufferId = BufferId(1_000_003);

/// Returns the resources `on_gpu_init` leaves behind: everything the culling bind
/// group needs except the light lists, whose size depends on the target.
fn initialised_resources() -> ForwardPlusGpuResources {
    ForwardPlusGpuResources {
        culling_layout: Some(CULLING_LAYOUT),
        culling_uniforms_buffer: Some(CULLING_UNIFORMS),
        light_buffer: Some(LIGHTS),
        ..Default::default()
    }
}

fn config(tile_size: TileSize, max_lights_per_tile: u32) -> ForwardPlusTileConfig {
    ForwardPlusTileConfig {
        tile_size,
        max_lights_per_tile,
        use_depth_prepass: false,
    }
}

fn grid(config: &ForwardPlusTileConfig, width: u32, height: u32) -> TileGrid {
    TileGrid::new(config, Extent2D { width, height })
}

/// Returns the light-list buffers and bind group the resources hold, as one value.
fn held(
    resources: &ForwardPlusGpuResources,
) -> (Option<BufferId>, Option<BufferId>, Option<BindGroupId>, u32) {
    (
        resources.light_index_buffer,
        resources.light_grid_buffer,
        resources.culling_bind_group,
        resources.tile_capacity,
    )
}

/// Returns the bytes `buffer` was made with.
fn size_of(gpu: &FakeGpu, buffer: BufferId) -> u64 {
    gpu.find(GpuKind::Buffer, buffer.0)
        .expect("a buffer this GPU made")
        .size()
}
