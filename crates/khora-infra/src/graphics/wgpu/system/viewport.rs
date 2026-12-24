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

//! The editor viewport target: creating it, following its panel's size,
//! its size.

use super::resize_debounce::clamp_extent;
use super::WgpuRenderSystem;
use khora_core::renderer::RenderError;
use std::time::Instant;

impl WgpuRenderSystem {
    /// Creates the editor viewport's offscreen target and registers it as an egui texture.
    ///
    /// Its size is held to what the device can render, from one pixel up.
    /// The returned id keeps showing the target across every resize asked with
    /// [`request_viewport_size`](Self::request_viewport_size); a panel shows it with
    /// [`viewport_image`](khora_core::ui::editor::ui_builder::UiBuilder::viewport_image).
    ///
    /// # Errors
    ///
    /// [`RenderError::NotInitialized`] before `init`, [`RenderError::Internal`]
    /// when the graphics context's lock is poisoned or a view of the target
    /// cannot be registered with the device.
    pub fn create_viewport_target(
        &mut self,
        width: u32,
        height: u32,
        overlay: &mut crate::ui::egui::overlay::EguiOverlay,
    ) -> Result<egui::TextureId, RenderError> {
        let device = (self.wgpu_device.as_ref()).ok_or(RenderError::NotInitialized)?;
        let size = clamp_extent((width, height), self.max_target_side());
        self.viewport.build(device, size)?;

        let gc = self
            .graphics_context_shared
            .as_ref()
            .ok_or(RenderError::NotInitialized)?
            .lock()
            .map_err(|_| RenderError::Internal("Context lock poisoned".into()))?;
        let color_view = (self.viewport.color_view()).ok_or(RenderError::NotInitialized)?;
        let egui_id = overlay.register_viewport_texture(&gc.device, color_view);
        self.viewport.show_in(egui_id);

        Ok(egui_id)
    }

    /// Asks for the viewport target to be `width` × `height` physical pixels,
    /// the size of its panel.
    ///
    /// Called once per frame by whoever lays the panel out; the target follows
    /// at the start of a frame, once the size has settled.
    pub fn request_viewport_size(&mut self, width: u32, height: u32) {
        self.viewport.request((width, height), Instant::now());
    }

    /// Rebuilds the viewport target at the requested size when the debounce
    /// says so. A failed rebuild keeps the old target.
    pub(super) fn settle_viewport_size(&mut self) {
        let Some(wanted) = self.viewport.settle(Instant::now()) else {
            return;
        };
        let max = self.max_target_side();
        let (width, height) = clamp_extent(wanted, max);
        if (width, height) == self.viewport_size() {
            return;
        }
        let Some(device) = &self.wgpu_device else {
            return;
        };
        if let Err(e) = self.viewport.build(device, (width, height)) {
            log::warn!("Viewport target not resized to {width}x{height}: {e}");
        }
    }

    /// Returns the current viewport dimensions `(width, height)` in pixels.
    pub fn viewport_size(&self) -> (u32, u32) {
        self.viewport.size()
    }
}
