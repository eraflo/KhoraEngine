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

//! The Forward+ light-list buffers follow the colour target's tile grid, and
//! the lane reads that target's size from its context.

use khora_core::renderer::TileSize;
use khora_testkit::{BoundResource, Event, FakeGpu, GpuKind, GpuObject};

use super::{
    config, grid, held, initialised_resources, size_of, CULLING_LAYOUT, CULLING_UNIFORMS, LIGHTS,
};

/// Bytes of a light-index buffer for `tiles` tiles: one `u32` per light slot.
fn index_bytes(tiles: u64, max_lights_per_tile: u64) -> u64 {
    tiles * max_lights_per_tile * 4
}

/// Bytes of a light-grid buffer for `tiles` tiles: an `(offset, count)` `u32` pair.
fn grid_bytes(tiles: u64) -> u64 {
    tiles * 2 * 4
}

// --- ensure_tile_buffers ---

#[test]
fn the_first_frame_creates_light_lists_sized_for_its_grid() {
    let device = FakeGpu::new();
    let config = config(TileSize::X16, 128);
    let mut resources = initialised_resources();

    resources
        .ensure_tile_buffers(&device, &config, &grid(&config, 1920, 1080))
        .expect("first frame allocates its light lists");

    let tiles = 120 * 68;
    assert_eq!(
        device.made_of(GpuKind::Buffer).len(),
        2,
        "{:?}",
        device.events()
    );
    assert_eq!(
        device.made_of(GpuKind::BindGroup).len(),
        1,
        "{:?}",
        device.events()
    );
    assert!(device.destroyed().is_empty());

    let index = resources.light_index_buffer.expect("light index buffer");
    let light_grid = resources.light_grid_buffer.expect("light grid buffer");
    assert_eq!(size_of(&device, index), index_bytes(tiles, 128));
    assert_eq!(size_of(&device, light_grid), grid_bytes(tiles));
    assert_eq!(resources.tile_capacity, tiles as u32);
    assert_eq!(
        resources.culling_bind_group.map(|group| group.0),
        Some(device.made_of(GpuKind::BindGroup)[0].id)
    );
}

#[test]
fn the_culling_bind_group_binds_uniforms_lights_index_and_grid() {
    let device = FakeGpu::new();
    let config = config(TileSize::X16, 128);
    let mut resources = initialised_resources();

    resources
        .ensure_tile_buffers(&device, &config, &grid(&config, 1024, 768))
        .expect("light lists allocated");

    let group = device.made_of(GpuKind::BindGroup).remove(0);
    let GpuObject::BindGroup {
        layout,
        mut entries,
    } = group.object
    else {
        unreachable!("a bind group");
    };
    entries.sort_by_key(|(binding, _)| *binding);
    assert_eq!(layout, CULLING_LAYOUT);
    assert_eq!(
        entries,
        [
            (0, CULLING_UNIFORMS),
            (1, LIGHTS),
            (2, resources.light_index_buffer.expect("index")),
            (3, resources.light_grid_buffer.expect("grid")),
        ]
        .map(|(binding, buffer)| (binding, BoundResource::Buffer(buffer)))
    );
}

#[test]
fn light_list_sizes_follow_the_tile_config() {
    let device = FakeGpu::new();
    let config = config(TileSize::X32, 256);
    let mut resources = initialised_resources();

    resources
        .ensure_tile_buffers(&device, &config, &grid(&config, 1384, 561))
        .expect("light lists allocated");

    let tiles = 44 * 18;
    let index = resources.light_index_buffer.expect("index");
    let light_grid = resources.light_grid_buffer.expect("grid");
    assert_eq!(size_of(&device, index), index_bytes(tiles, 256));
    assert_eq!(size_of(&device, light_grid), grid_bytes(tiles));
    assert_eq!(resources.tile_capacity, tiles as u32);
}

#[test]
fn a_grid_the_light_lists_already_hold_creates_nothing() {
    let device = FakeGpu::new();
    let config = config(TileSize::X16, 128);
    let mut resources = initialised_resources();
    resources
        .ensure_tile_buffers(&device, &config, &grid(&config, 1920, 1080))
        .expect("first frame");
    let before = held(&resources);
    device.forget();

    resources
        .ensure_tile_buffers(&device, &config, &grid(&config, 1920, 1080))
        .expect("same grid");
    assert!(
        device.events().is_empty(),
        "the same grid reallocates nothing"
    );
    assert_eq!(held(&resources), before);

    resources
        .ensure_tile_buffers(&device, &config, &grid(&config, 1024, 768))
        .expect("smaller grid");
    assert!(
        device.events().is_empty(),
        "a shrinking target keeps its buffers"
    );
    assert_eq!(held(&resources), before);
    assert_eq!(resources.tile_capacity, 120 * 68);
}

#[test]
fn a_larger_grid_replaces_the_light_lists_and_frees_the_old_ones() {
    let device = FakeGpu::new();
    let config = config(TileSize::X16, 128);
    let mut resources = initialised_resources();
    resources
        .ensure_tile_buffers(&device, &config, &grid(&config, 1024, 768))
        .expect("first frame");
    let (old_index, old_grid, old_group, _) = held(&resources);
    let (old_index, old_grid, old_group) = (
        old_index.expect("index"),
        old_grid.expect("grid"),
        old_group.expect("bind group"),
    );
    device.forget();

    resources
        .ensure_tile_buffers(&device, &config, &grid(&config, 1920, 1080))
        .expect("larger grid");

    let tiles = 120 * 68;
    let new_index = resources.light_index_buffer.expect("index");
    let new_grid = resources.light_grid_buffer.expect("grid");
    let new_group = resources.culling_bind_group.expect("bind group");
    assert_eq!(
        device.made_of(GpuKind::Buffer).len(),
        2,
        "{:?}",
        device.events()
    );
    assert_eq!(size_of(&device, new_index), index_bytes(tiles, 128));
    assert_eq!(size_of(&device, new_grid), grid_bytes(tiles));
    assert_eq!(device.made_of(GpuKind::BindGroup).len(), 1);
    assert_eq!(device.made_of(GpuKind::BindGroup)[0].id, new_group.0);
    assert_ne!(new_group, old_group);
    assert_eq!(resources.tile_capacity, tiles as u32);

    let mut destroyed = device.destroyed_of(GpuKind::Buffer);
    destroyed.sort();
    let mut expected = vec![old_index.0, old_grid.0];
    expected.sort();
    assert_eq!(destroyed, expected, "exactly the old light lists are freed");
    assert_eq!(device.destroyed_of(GpuKind::BindGroup), [old_group.0]);

    // The old resources are freed only once their replacements exist.
    let events = device.events();
    let last_create = events
        .iter()
        .rposition(|event| matches!(event, Event::Made(_)))
        .expect("creations");
    let first_destroy = events
        .iter()
        .position(|event| matches!(event, Event::Destroyed(..)))
        .expect("destructions");
    assert!(last_create < first_destroy, "{events:?}");
}

#[test]
fn a_grid_without_tiles_creates_nothing() {
    let device = FakeGpu::new();
    let config = config(TileSize::X16, 128);
    let mut resources = initialised_resources();

    for (width, height) in [(0, 1080), (1920, 0), (0, 0)] {
        resources
            .ensure_tile_buffers(&device, &config, &grid(&config, width, height))
            .expect("a zero-sized target is not an error");
    }

    assert!(device.events().is_empty(), "never a zero-sized buffer");
    assert_eq!(held(&resources), (None, None, None, 0));
}

#[test]
fn a_failed_regrow_keeps_the_previous_light_lists() {
    let device = FakeGpu::new();
    let config = config(TileSize::X16, 128);
    let mut resources = initialised_resources();
    resources
        .ensure_tile_buffers(&device, &config, &grid(&config, 1024, 768))
        .expect("first frame");
    let before = held(&resources);
    device.forget();
    device.refuse_when(|ask| ask.makes(&[GpuKind::Buffer, GpuKind::BindGroup]));

    let result = resources.ensure_tile_buffers(&device, &config, &grid(&config, 1920, 1080));

    assert!(result.is_err(), "a refused allocation is reported");
    assert_eq!(
        held(&resources),
        before,
        "the previous light lists stay bound"
    );
    let (old_index, old_grid, old_group, _) = before;
    for (kind, id) in [
        (GpuKind::Buffer, old_index.expect("index").0),
        (GpuKind::Buffer, old_grid.expect("grid").0),
        (GpuKind::BindGroup, old_group.expect("bind group").0),
    ] {
        assert!(
            !device.is_destroyed(kind, id),
            "{kind:?} {id}: {:?}",
            device.destroyed()
        );
    }
}
