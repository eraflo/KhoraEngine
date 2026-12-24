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
use crate::graphics::wgpu::conversions::IntoWgpu;
use crate::graphics::wgpu::device::WgpuDevice;
use khora_core::renderer::api::resource::{TextureFormat, TextureViewId};
use khora_core::renderer::{GraphicsDevice, RenderError};
use std::time::Instant;

/// The viewport's colour format: always bindable in shaders, so the editor can show it in a panel.
pub(super) const COLOR_FORMAT: TextureFormat = TextureFormat::Rgba8UnormSrgb;

/// The offscreen target the editor's viewport is drawn into, built whole or not at all.
#[derive(Default)]
pub(super) struct ViewportTarget {
    built: Option<BuiltViewport>,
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
        let current = self.built.as_ref()?.size;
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
        let gpu = device.wgpu_device();
        let (width, height) = size;
        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };

        let color_tex = gpu.create_texture(&wgpu::TextureDescriptor {
            label: Some("viewport_color"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: COLOR_FORMAT.into_wgpu(),
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });

        let depth_tex = gpu.create_texture(&wgpu::TextureDescriptor {
            label: Some("viewport_depth"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });

        let color_id = device
            .register_texture_view(&color_tex, Some("viewport_color_view"))
            .map_err(|e| RenderError::Internal(format!("register viewport color view: {e}")))?;
        let depth_id = device
            .register_texture_view(&depth_tex, Some("viewport_depth_view"))
            .map_err(|e| RenderError::Internal(format!("register viewport depth view: {e}")))?;

        let old = self.built.replace(BuiltViewport {
            size,
            color: color_tex.create_view(&wgpu::TextureViewDescriptor::default()),
            color_id,
            depth_id,
        });
        if let Some(egui) = &mut self.egui {
            egui.stale = true;
        }
        // Only the ids go: the GPU keeps the old textures alive while
        // submitted work or egui's bind group still references them.
        for id in old.iter().flat_map(|old| [old.color_id, old.depth_id]) {
            if let Err(e) = device.destroy_texture_view(id) {
                log::warn!("Viewport target: old view not unregistered: {e}");
            }
        }

        log::debug!("Viewport target built: {width}x{height} ({COLOR_FORMAT:?})");
        Ok(())
    }

    /// Returns the target's size in pixels, `(0, 0)` before it exists.
    pub(super) fn size(&self) -> (u32, u32) {
        self.built.as_ref().map_or((0, 0), |built| built.size)
    }

    /// Returns the ids of the colour and depth views, `None` before the target exists.
    pub(super) fn view_ids(&self) -> Option<(TextureViewId, TextureViewId)> {
        (self.built.as_ref()).map(|built| (built.color_id, built.depth_id))
    }

    /// Returns the colour view, `None` before the target exists.
    pub(super) fn color_view(&self) -> Option<&wgpu::TextureView> {
        self.built.as_ref().map(|built| &built.color)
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
        let view = self.built.as_ref()?.color.clone();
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
            for view in [built.color_id, built.depth_id] {
                let _ = device.destroy_texture_view(view);
            }
        }
    }
}

/// A target's textures, reached through their views, and the size they have.
struct BuiltViewport {
    size: (u32, u32),
    color: wgpu::TextureView,
    color_id: TextureViewId,
    depth_id: TextureViewId,
}

/// The egui texture that shows the target.
struct EguiBinding {
    texture: egui::TextureId,
    /// The target was rebuilt and egui still shows the previous colour view.
    stale: bool,
}
