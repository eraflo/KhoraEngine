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

//! A renderer that draws into textures of its own and gives the pixels back.

mod adapter;
mod read_back;
mod render_system;

pub use self::adapter::OffscreenAdapter;

use super::color_depth_target::ColorDepthTarget;
use super::device::WgpuDevice;
use super::engine_device::EngineDevice;
use khora_core::math::Extent2D;
use khora_core::renderer::api::device::RenderStats;
use khora_core::renderer::RenderError;
use std::sync::Arc;

/// The wgpu [`RenderSystem`](khora_core::renderer::traits::RenderSystem) that needs no window.
///
/// It is ready as soon as it is made; its frames are read with
/// [`read_pixels`](Self::read_pixels).
#[derive(Debug)]
pub struct OffscreenRenderSystem {
    /// The device and the textures it draws into; `None` once shut down.
    opened: Option<Opened>,
    /// The size the next frame has.
    wanted: (u32, u32),
    stats: RenderStats,
}

impl OffscreenRenderSystem {
    /// Creates a renderer whose frames are `size` pixels, on `adapter`.
    ///
    /// # Errors
    ///
    /// [`RenderError::InitializationFailed`] when the machine has no such
    /// adapter, or when a side of `size` is zero or past the device's limit.
    pub fn new(size: Extent2D, adapter: OffscreenAdapter) -> Result<Self, RenderError> {
        let wanted = (size.width, size.height);
        let sides = 1..=EngineDevice::limits().max_texture_dimension_2d;
        if !(sides.contains(&wanted.0) && sides.contains(&wanted.1)) {
            return Err(RenderError::InitializationFailed(format!(
                "a frame of {}x{} cannot be rendered: each side is {sides:?} pixels",
                wanted.0, wanted.1
            )));
        }
        let device = pollster::block_on(adapter.open())
            .map_err(|e| RenderError::InitializationFailed(e.to_string()))?;
        Ok(Self {
            opened: Some(Opened {
                target: target_of(&device, wanted)?,
                device: Arc::new(device),
            }),
            wanted,
            stats: RenderStats::default(),
        })
    }

    /// Returns the last frame's colour: RGBA8 sRGB rows from the top, without padding.
    ///
    /// Waits until the GPU has drawn it. Before the first frame, every pixel is
    /// transparent black.
    ///
    /// # Errors
    ///
    /// [`RenderError::NotInitialized`] after a shutdown,
    /// [`RenderError::RenderingFailed`] once the device has refused a command (the
    /// image may miss a part), and an error when the device is lost or cannot
    /// copy the pixels out.
    pub fn read_pixels(&self) -> Result<Vec<u8>, RenderError> {
        let opened = self.opened.as_ref().ok_or(RenderError::NotInitialized)?;
        opened.device.check_health()?;
        read_back::read_pixels(&opened.device, opened.target.color().texture())
    }
}

/// What a renderer holds until it is shut down.
#[derive(Debug)]
struct Opened {
    device: Arc<WgpuDevice>,
    target: ColorDepthTarget,
}

/// Builds the textures of a frame of `size` pixels, its colour copied out by [`read_back`].
fn target_of(device: &WgpuDevice, size: (u32, u32)) -> Result<ColorDepthTarget, RenderError> {
    ColorDepthTarget::new(device, "offscreen", size, wgpu::TextureUsages::COPY_SRC)
}

#[cfg(test)]
mod tests;
