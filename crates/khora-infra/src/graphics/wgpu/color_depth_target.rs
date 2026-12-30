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

//! A colour texture and its depth, drawn into without a window.

use super::conversions::IntoWgpu;
use super::device::WgpuDevice;
use khora_core::renderer::api::resource::{TextureFormat, TextureViewId};
use khora_core::renderer::{GraphicsDevice, RenderError};

/// A colour texture and a depth texture of one size, their views registered on the device.
///
/// The views stay registered until [`release`](Self::release).
#[derive(Debug)]
pub(super) struct ColorDepthTarget {
    size: (u32, u32),
    color: wgpu::TextureView,
    color_id: TextureViewId,
    depth_id: TextureViewId,
}

impl ColorDepthTarget {
    /// The colour texture's format, always bindable in shaders.
    pub(super) const COLOR_FORMAT: TextureFormat = TextureFormat::Rgba8UnormSrgb;

    /// Builds both textures at `size` pixels, named after `label`.
    ///
    /// `color_usage` is what the colour is used as besides being drawn into.
    ///
    /// # Errors
    ///
    /// [`RenderError::Internal`] when a view cannot be registered.
    pub(super) fn new(
        device: &WgpuDevice,
        label: &str,
        size: (u32, u32),
        color_usage: wgpu::TextureUsages,
    ) -> Result<Self, RenderError> {
        let texture = |part: &str, format: TextureFormat, usage: wgpu::TextureUsages| {
            device
                .wgpu_device()
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(&format!("{label}_{part}")),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: format.into_wgpu(),
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage,
                    view_formats: &[],
                })
        };
        let register = |part: &str, texture: &wgpu::Texture| {
            device
                .register_texture_view(texture, Some(&format!("{label}_{part}_view")))
                .map_err(|e| RenderError::Internal(format!("register {label} {part} view: {e}")))
        };

        let color = texture("color", Self::COLOR_FORMAT, color_usage);
        let depth = texture(
            "depth",
            TextureFormat::Depth32Float,
            wgpu::TextureUsages::empty(),
        );
        let target = Self {
            size,
            color: color.create_view(&wgpu::TextureViewDescriptor::default()),
            color_id: register("color", &color)?,
            depth_id: register("depth", &depth)?,
        };
        log::debug!("Target `{label}` built: {}x{}", size.0, size.1);
        Ok(target)
    }

    /// Returns the size in pixels.
    pub(super) fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Returns the ids of the colour and depth views.
    pub(super) fn view_ids(&self) -> (TextureViewId, TextureViewId) {
        (self.color_id, self.depth_id)
    }

    /// Returns the colour view.
    pub(super) fn color(&self) -> &wgpu::TextureView {
        &self.color
    }

    /// Unregisters both views from `device`.
    ///
    /// Only the ids go: the GPU keeps the textures alive while submitted work
    /// or a bind group still references them.
    pub(super) fn release(self, device: &WgpuDevice) {
        for id in [self.color_id, self.depth_id] {
            if let Err(e) = device.destroy_texture_view(id) {
                log::warn!("Target view not unregistered: {e}");
            }
        }
    }
}
