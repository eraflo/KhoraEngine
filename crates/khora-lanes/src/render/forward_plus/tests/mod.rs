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
use khora_core::renderer::api::command::BindGroupLayoutId;
use khora_core::renderer::api::resource::BufferId;
use khora_core::renderer::{ForwardPlusTileConfig, TileSize};
use khora_testkit::{FakeGpu, FakePipelines, GpuKind};

/// Ids far above anything the GPU of a test hands out.
const CULLING_LAYOUT: BindGroupLayoutId = BindGroupLayoutId(1_000_001);
const CULLING_UNIFORMS: BufferId = BufferId(1_000_002);
const LIGHTS: BufferId = BufferId(1_000_003);

/// Returns the resources a prepare leaves behind: built on a GPU of their own, with no
/// light lists yet, what the culling bind group binds named by the ids above.
fn initialised_resources() -> ForwardPlusGpuResources {
    let mut resources = ForwardPlusGpuResources::build(&FakeGpu::new(), &FakePipelines::default())
        .expect("a healthy device builds them");
    resources.culling_layout = CULLING_LAYOUT;
    resources.culling_uniforms_buffer = CULLING_UNIFORMS;
    resources.light_buffer = LIGHTS;
    resources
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

/// Returns the bytes `buffer` was made with.
fn size_of(gpu: &FakeGpu, buffer: BufferId) -> u64 {
    gpu.find(GpuKind::Buffer, buffer.0)
        .expect("a buffer this GPU made")
        .size()
}
