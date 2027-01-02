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

//! The light lists the culling pass fills, one per tile of the target.

use super::gpu::{create_buffers, destroy_buffers};
use super::ForwardPlusGpuResources;
use khora_core::renderer::api::command::{BindGroupDescriptor, BindGroupEntry, BindGroupId};
use khora_core::renderer::api::resource::{BufferDescriptor, BufferId, BufferUsage};
use khora_core::renderer::error::ResourceError;
use khora_core::renderer::{ForwardPlusTileConfig, GraphicsDevice};
use std::borrow::Cow;

/// Light slots per tile in the culling shader's light-index list.
///
/// It is `MAX_LIGHTS_PER_TILE` of `light_culling.wgsl`, which indexes the list
/// at `tile * MAX_LIGHTS_PER_TILE`; a test keeps them equal.
pub(crate) const CULLING_SHADER_LIGHTS_PER_TILE: u32 = 128;

/// The light lists of a number of tiles, and the culling pass's bind group over them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileLists {
    /// Each tile's list of light indices.
    pub light_index_buffer: BufferId,
    /// Each tile's (offset, count) pair into the light indices.
    pub light_grid_buffer: BufferId,
    /// The culling pass's bind group.
    pub culling_bind_group: BindGroupId,
    /// How many tiles the two buffers hold.
    pub tile_capacity: u32,
}

impl TileLists {
    /// Builds the lists of `tiles` tiles, and their bind group with the culling
    /// uniforms and the lights of `resources`.
    ///
    /// # Errors
    ///
    /// Returns a [`ResourceError`] when the device refuses a buffer or the bind
    /// group; what was made before it is given back.
    pub(super) fn build(
        device: &dyn GraphicsDevice,
        resources: &ForwardPlusGpuResources,
        config: &ForwardPlusTileConfig,
        tiles: u32,
    ) -> Result<Self, ResourceError> {
        let u32_size = std::mem::size_of::<u32>() as u64;
        // One slot per light a tile can hold, then an (offset, count) pair per
        // tile. The culling shader lays tile `t`'s lights out at
        // `t * CULLING_SHADER_LIGHTS_PER_TILE` whatever the config says, so the
        // stride never drops below it.
        let lights_per_tile = config
            .max_lights_per_tile
            .max(CULLING_SHADER_LIGHTS_PER_TILE);
        let list = |label: &'static str, entries_per_tile: u32| BufferDescriptor {
            label: Some(Cow::Borrowed(label)),
            size: u64::from(tiles) * u64::from(entries_per_tile) * u32_size,
            usage: BufferUsage::STORAGE | BufferUsage::COPY_DST,
            mapped_at_creation: false,
        };
        let buffers = create_buffers(
            device,
            [
                list("Forward+ Light Index Buffer", lights_per_tile),
                list("Forward+ Light Grid Buffer", 2),
            ],
        )?;
        let [light_index_buffer, light_grid_buffer] = buffers;
        let culling_bind_group = device
            .create_bind_group(&BindGroupDescriptor {
                label: Some("Forward+ Culling Bind Group"),
                layout: resources.culling_layout,
                entries: &[
                    BindGroupEntry::buffer(0, resources.culling_uniforms_buffer, 0, None),
                    BindGroupEntry::buffer(1, resources.light_buffer, 0, None),
                    BindGroupEntry::buffer(2, light_index_buffer, 0, None),
                    BindGroupEntry::buffer(3, light_grid_buffer, 0, None),
                ],
            })
            .inspect_err(|_| destroy_buffers(device, &buffers))?;
        Ok(Self {
            light_index_buffer,
            light_grid_buffer,
            culling_bind_group,
            tile_capacity: tiles,
        })
    }

    /// Gives the bind group and the buffers back.
    pub(super) fn destroy(self, device: &dyn GraphicsDevice) {
        if let Err(error) = device.destroy_bind_group(self.culling_bind_group) {
            log::warn!("Forward+: the culling bind group could not be destroyed: {error:?}");
        }
        destroy_buffers(device, &[self.light_index_buffer, self.light_grid_buffer]);
    }
}
