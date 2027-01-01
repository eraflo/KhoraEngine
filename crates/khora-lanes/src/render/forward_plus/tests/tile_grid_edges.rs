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

//! The Forward+ light lists at the edges: what the culling shader indexes,
//! allocations that fail half-way, a lane torn down after a regrow, and the
//! frame path that sizes and dispatches from the colour target.

use khora_core::renderer::TileSize;
use khora_testkit::{FakeGpu, GpuKind};

use super::super::gpu_resources::CULLING_SHADER_LIGHTS_PER_TILE;
use super::super::ForwardPlusGpuResources;
use super::{config, grid, held, initialised_resources, size_of};

/// The objects a light list takes.
const LIGHT_LIST: [GpuKind; 2] = [GpuKind::Buffer, GpuKind::BindGroup];

/// The light-culling compute shader the light lists are bound to.
const LIGHT_CULLING_WGSL: &str = include_str!(
    "../../../../../khora-infra/src/graphics/shader/shaders/pipelines/light_culling.wgsl"
);

/// The per-tile stride the culling shader writes the light-index list with
/// (`offset = tile_index * MAX_LIGHTS_PER_TILE`).
fn shader_lights_per_tile() -> u64 {
    LIGHT_CULLING_WGSL
        .lines()
        .find_map(|line| {
            let rest = line
                .trim()
                .strip_prefix("const MAX_LIGHTS_PER_TILE: u32 =")?;
            rest.trim()
                .trim_end_matches(';')
                .trim_end_matches('u')
                .parse()
                .ok()
        })
        .expect("light_culling.wgsl declares MAX_LIGHTS_PER_TILE")
}

#[test]
fn the_lanes_light_stride_is_the_culling_shaders() {
    assert_eq!(
        u64::from(CULLING_SHADER_LIGHTS_PER_TILE),
        shader_lights_per_tile(),
        "the light-index list is laid out by light_culling.wgsl's MAX_LIGHTS_PER_TILE"
    );
}

// --- What the culling shader indexes ---

#[test]
fn the_light_index_list_holds_the_culling_shaders_stride_for_every_tile() {
    // The culling shader writes tile `t`'s lights at `t * MAX_LIGHTS_PER_TILE`
    // (a WGSL constant), whatever the config's budget: the buffer must reach
    // the last tile's last slot, or the writes for the upper tiles fall off it.
    let device = FakeGpu::new();
    let config = config(TileSize::X16, 64);
    let mut resources = initialised_resources();

    resources
        .ensure_tile_buffers(&device, &config, &grid(&config, 1920, 1080))
        .expect("light lists allocated");

    let tiles = 120 * 68;
    let index = resources.light_index_buffer.expect("index");
    let needed = tiles * shader_lights_per_tile() * 4;
    assert!(
        size_of(&device, index) >= needed,
        "light index list is {} bytes; the culling shader writes up to {needed}",
        size_of(&device, index)
    );
}

#[test]
fn a_zero_light_budget_never_creates_a_zero_sized_light_list() {
    let device = FakeGpu::new();
    let config = config(TileSize::X16, 0);
    let mut resources = initialised_resources();

    let _ = resources.ensure_tile_buffers(&device, &config, &grid(&config, 1920, 1080));

    let empty: Vec<_> = device
        .made_of(GpuKind::Buffer)
        .into_iter()
        .filter(|made| made.size() == 0)
        .collect();
    assert!(empty.is_empty(), "zero-sized buffers created: {empty:?}");
}

// --- Allocations that fail half-way ---

#[test]
fn a_light_grid_that_fails_to_allocate_frees_the_new_index_list() {
    let device = FakeGpu::new();
    let config = config(TileSize::X16, 128);
    let mut resources = initialised_resources();
    resources
        .ensure_tile_buffers(&device, &config, &grid(&config, 1024, 768))
        .expect("first frame");
    let before = held(&resources);
    device.forget();
    // The index list is created, the grid is refused.
    device.refuse_the(2, &LIGHT_LIST);

    let result = resources.ensure_tile_buffers(&device, &config, &grid(&config, 1920, 1080));

    assert!(result.is_err(), "the refused grid is reported");
    assert_eq!(held(&resources), before, "the previous light lists stay");
    let created = device.made_of(GpuKind::Buffer);
    assert_eq!(created.len(), 1, "{:?}", device.events());
    assert_eq!(
        device.destroyed_of(GpuKind::Buffer),
        vec![created[0].id],
        "the orphaned new index list is freed, nothing else"
    );
    assert!(device.destroyed_of(GpuKind::BindGroup).is_empty());
}

#[test]
fn a_culling_bind_group_that_fails_frees_both_new_light_lists() {
    let device = FakeGpu::new();
    let config = config(TileSize::X16, 128);
    let mut resources = initialised_resources();
    // First frame: index and grid are created, the bind group is refused.
    device.refuse_the(3, &LIGHT_LIST);

    let result = resources.ensure_tile_buffers(&device, &config, &grid(&config, 1024, 768));

    assert!(result.is_err());
    assert_eq!(
        held(&resources),
        (None, None, None, 0),
        "nothing is half-held"
    );
    let mut created: Vec<_> = device
        .made_of(GpuKind::Buffer)
        .into_iter()
        .map(|made| made.id)
        .collect();
    let mut destroyed = device.destroyed_of(GpuKind::Buffer);
    created.sort();
    destroyed.sort();
    assert_eq!(created.len(), 2);
    assert_eq!(destroyed, created, "both new buffers are freed");

    // The next frame, with a healthy device, allocates normally.
    device.forget();
    resources
        .ensure_tile_buffers(&device, &config, &grid(&config, 1024, 768))
        .expect("the retry allocates");
    assert_eq!(resources.tile_capacity, 64 * 48);
}

#[test]
fn light_lists_requested_before_gpu_initialisation_fail_and_create_nothing() {
    let device = FakeGpu::new();
    let config = config(TileSize::X16, 128);
    let mut resources = ForwardPlusGpuResources::default();

    let result = resources.ensure_tile_buffers(&device, &config, &grid(&config, 1920, 1080));

    assert!(result.is_err());
    assert!(device.events().is_empty());
    assert_eq!(held(&resources), (None, None, None, 0));
}
