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

//! The editor viewport's offscreen target: its textures, its size and the egui texture showing it.

use super::resize_debounce::ResizeDebounce;
use crate::graphics::wgpu::color_depth_target::ColorDepthTarget;
use crate::graphics::wgpu::device::WgpuDevice;
use khora_core::renderer::api::resource::{TextureFormat, TextureViewId};
use khora_core::renderer::RenderError;
use std::time::Instant;

/// The viewport's colour format: always bindable in shaders, so the editor can show it in a panel.
pub(super) const COLOR_FORMAT: TextureFormat = ColorDepthTarget::COLOR_FORMAT;

/// The offscreen target the editor's viewport is drawn into, built whole or not at all.
#[derive(Default)]
pub(super) struct ViewportTarget {
    built: Option<ColorDepthTarget>,
    /// The size the viewport's panel asks for, until it settles.
    resize: ResizeDebounce,
    egui: Option<EguiBinding>,
}

impl ViewportTarget {
    /// Asks for the target to be `size` physical pixels; it follows once the size settles.
    pub(super) fn request(&mut self, size: (u32, u32), now: Instant) {
        self.resize.request(size, now);
    }

    /// Returns the size to rebuild the target at, if it is time; `None` before the target exists.
    pub(super) fn settle(&mut self, now: Instant) -> Option<(u32, u32)> {
        let current = self.built.as_ref()?.size();
        self.resize.poll(current, now)
    }

    /// Builds the target at `size`, replacing the previous one and unregistering its views.
    ///
    /// What egui shows is stale until [`take_retarget`](Self::take_retarget) hands the new view over.
    ///
    /// # Errors
    ///
    /// [`RenderError::Internal`] when a view cannot be registered: the previous target is kept.
    pub(super) fn build(
        &mut self,
        device: &WgpuDevice,
        size: (u32, u32),
    ) -> Result<(), RenderError> {
        let target = ColorDepthTarget::new(
            device,
            "viewport",
            size,
            wgpu::TextureUsages::TEXTURE_BINDING,
        )?;
        let old = self.built.replace(target);
        if let Some(egui) = &mut self.egui {
            egui.stale = true;
        }
        if let Some(old) = old {
            old.release(device);
        }
        Ok(())
    }

    /// Returns the target's size in pixels, `(0, 0)` before it exists.
    pub(super) fn size(&self) -> (u32, u32) {
        self.built.as_ref().map_or((0, 0), ColorDepthTarget::size)
    }

    /// Returns the ids of the colour and depth views, `None` before the target exists.
    pub(super) fn view_ids(&self) -> Option<(TextureViewId, TextureViewId)> {
        self.built.as_ref().map(ColorDepthTarget::view_ids)
    }

    /// Returns the colour view, `None` before the target exists.
    pub(super) fn color_view(&self) -> Option<&wgpu::TextureView> {
        self.built.as_ref().map(ColorDepthTarget::color)
    }

    /// Records that `texture` shows the target as it is built.
    pub(super) fn show_in(&mut self, texture: egui::TextureId) {
        self.egui = Some(EguiBinding {
            texture,
            stale: false,
        });
    }

    /// Takes the egui texture to re-point and the colour view to give it, once after each rebuild.
    pub(super) fn take_retarget(&mut self) -> Option<(egui::TextureId, wgpu::TextureView)> {
        let egui = self.egui.as_mut().filter(|egui| egui.stale)?;
        let view = self.built.as_ref()?.color().clone();
        egui.stale = false;
        Some((egui.texture, view))
    }

    /// Records that egui did not get the view taken: it is handed over again next time.
    pub(super) fn retarget_failed(&mut self) {
        if let Some(egui) = &mut self.egui {
            egui.stale = true;
        }
    }

    /// Unregisters the target's views and forgets it, its pending size and the egui texture included.
    pub(super) fn release(&mut self, device: &WgpuDevice) {
        if let Some(built) = std::mem::take(self).built {
            built.release(device);
        }
    }
}

/// The egui texture that shows the target.
struct EguiBinding {
    texture: egui::TextureId,
    /// The target was rebuilt and egui still shows the previous colour view.
    stale: bool,
}
