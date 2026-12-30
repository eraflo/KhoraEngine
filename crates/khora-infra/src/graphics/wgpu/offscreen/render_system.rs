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

//! `RenderSystem` for the offscreen renderer: frames, resize, stats.

use super::{target_of, OffscreenRenderSystem};
use crate::graphics::wgpu::color_depth_target::ColorDepthTarget;
use crate::graphics::wgpu::engine_device::EngineDevice;
use crate::graphics::wgpu::system::clamp_extent;
use khora_core::math::Extent2D;
use khora_core::platform::window::KhoraWindow;
use khora_core::renderer::api::device::{GraphicsAdapterInfo, RenderStats};
use khora_core::renderer::api::resource::TextureFormat;
use khora_core::renderer::traits::{FrameTargets, RenderSystem};
use khora_core::renderer::{GraphicsDevice, RenderError};
use khora_core::telemetry::ResourceMonitor;
use std::sync::Arc;

impl RenderSystem for OffscreenRenderSystem {
    /// Returns the monitor of the renderer's video memory; the window is not used.
    fn init(
        &mut self,
        _window: &dyn KhoraWindow,
    ) -> Result<Vec<Arc<dyn ResourceMonitor>>, RenderError> {
        let opened = self.opened.as_ref().ok_or(RenderError::NotInitialized)?;
        Ok(vec![Arc::clone(&opened.device) as Arc<dyn ResourceMonitor>])
    }

    /// Gives the frames a new size, from the next one on.
    ///
    /// A zero side is ignored; a side past the device's limit is brought to it.
    fn resize(&mut self, new_width: u32, new_height: u32) {
        if new_width == 0 || new_height == 0 {
            log::warn!("OffscreenRenderSystem: ignoring a resize to {new_width}x{new_height}");
            return;
        }
        let longest = EngineDevice::limits().max_texture_dimension_2d;
        self.wanted = clamp_extent((new_width, new_height), longest);
    }

    fn begin_frame(&mut self) -> Result<FrameTargets, RenderError> {
        let opened = self.opened.as_mut().ok_or(RenderError::NotInitialized)?;
        let device = &opened.device;
        // One frame at a time on the GPU. The wait also runs the device's
        // callbacks, which say whether it is lost.
        device.wait_for_last_submission();
        device.check_health()?;
        if opened.target.size() != self.wanted {
            let resized = target_of(device, self.wanted)?;
            std::mem::replace(&mut opened.target, resized).release(device);
        }
        let (color, depth) = opened.target.view_ids();
        Ok(FrameTargets {
            color,
            depth: Some(depth),
            size: Extent2D {
                width: self.wanted.0,
                height: self.wanted.1,
            },
            color_format: ColorDepthTarget::COLOR_FORMAT,
            depth_format: Some(TextureFormat::Depth32Float),
        })
    }

    /// Counts the frame; there is nothing to present.
    fn end_frame(&mut self) -> Result<RenderStats, RenderError> {
        let opened = self.opened.as_ref().ok_or(RenderError::NotInitialized)?;
        opened.device.check_health()?;
        self.stats.frame_number += 1;
        Ok(self.stats.clone())
    }

    fn get_last_frame_stats(&self) -> &RenderStats {
        &self.stats
    }

    fn supports_feature(&self, feature_name: &str) -> bool {
        (self.opened.as_ref()).is_some_and(|opened| opened.device.supports_feature(feature_name))
    }

    fn shutdown(&mut self) {
        if let Some(opened) = self.opened.take() {
            opened.device.poll_device_blocking();
            opened.target.release(&opened.device);
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn get_adapter_info(&self) -> Option<GraphicsAdapterInfo> {
        (self.opened.as_ref()).map(|opened| opened.device.get_adapter_info())
    }

    /// # Panics
    ///
    /// Panics after a shutdown: there is no device to give.
    fn graphics_device(&self) -> Arc<dyn GraphicsDevice> {
        let opened = (self.opened.as_ref())
            .expect("OffscreenRenderSystem::graphics_device called after shutdown");
        opened.device.clone()
    }
}
