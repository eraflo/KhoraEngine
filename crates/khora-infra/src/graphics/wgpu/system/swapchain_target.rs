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

//! The window's target: its wanted size, its depth buffer and the frame acquired from it.

use super::resize_debounce::ResizeDebounce;
use crate::graphics::wgpu::device::WgpuDevice;
use khora_core::math::Extent3D;
use khora_core::renderer::api::resource::{
    ImageAspect, SampleCount, TextureDescriptor, TextureDimension, TextureFormat, TextureId,
    TextureUsage, TextureViewDescriptor, TextureViewId,
};
use khora_core::renderer::{GraphicsDevice, RenderError};
use std::borrow::Cow;
use std::time::Instant;

/// The size wanted for the window's surface, the depth built for it and the frame acquired from it.
#[derive(Default)]
pub(super) struct SwapchainTarget {
    /// The window's size, in physical pixels.
    wanted: (u32, u32),
    /// The wanted size, until it settles.
    resize: ResizeDebounce,
    /// The depth texture and its view.
    depth: Option<(TextureId, TextureViewId)>,
    /// The frame acquired and not presented yet.
    frame: Option<wgpu::SurfaceTexture>,
    /// The view of the last frame acquired.
    frame_view: Option<TextureViewId>,
}

impl SwapchainTarget {
    /// Records the window's size; the surface follows it once it settles.
    pub(super) fn want(&mut self, size: (u32, u32)) {
        self.wanted = size;
    }

    /// Returns the window's size as last recorded.
    pub(super) fn wanted(&self) -> (u32, u32) {
        self.wanted
    }

    /// Returns the size to configure the surface to, if it is time; called once per frame.
    ///
    /// `configured` is the size the surface has.
    pub(super) fn settle(&mut self, configured: (u32, u32), now: Instant) -> Option<(u32, u32)> {
        self.resize.request(self.wanted, now);
        self.resize.poll(configured, now)
    }

    /// Rebuilds the depth at the wanted size, destroying the previous one.
    ///
    /// Does nothing at a zero size.
    ///
    /// # Errors
    ///
    /// Fails when the device cannot make the texture or its view: there is no depth then.
    pub(super) fn rebuild_depth(&mut self, device: &WgpuDevice) -> Result<(), RenderError> {
        let (width, height) = self.wanted;
        if width == 0 || height == 0 {
            return Ok(());
        }

        if let Some((old_texture, old_view)) = self.depth.take() {
            let _ = device.destroy_texture_view(old_view);
            let _ = device.destroy_texture(old_texture);
        }

        let texture_desc = TextureDescriptor {
            label: Some(Cow::Borrowed("Depth Texture")),
            size: Extent3D {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: SampleCount::X1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Depth32Float,
            usage: TextureUsage::RENDER_ATTACHMENT,
            view_formats: Cow::Borrowed(&[]),
        };

        let texture_id = device.create_texture(&texture_desc).map_err(|e| {
            RenderError::InitializationFailed(format!("Failed to create depth texture: {:?}", e))
        })?;

        let view_desc = TextureViewDescriptor {
            label: Some(Cow::Borrowed("Depth Texture View")),
            format: Some(TextureFormat::Depth32Float),
            dimension: None,
            aspect: ImageAspect::DepthOnly,
            base_mip_level: 0,
            mip_level_count: None,
            base_array_layer: 0,
            array_layer_count: None,
        };

        let view_id = device
            .create_texture_view(texture_id, &view_desc)
            .map_err(|e| {
                RenderError::InitializationFailed(format!(
                    "Failed to create depth texture view: {:?}",
                    e
                ))
            })?;

        self.depth = Some((texture_id, view_id));

        log::info!("Depth texture created: {width}x{height} (Depth32Float)");

        Ok(())
    }

    /// Returns the depth's view, `None` before one is built.
    pub(super) fn depth_view(&self) -> Option<TextureViewId> {
        self.depth.map(|(_, view)| view)
    }

    /// Holds `frame` until it is taken and registers its view, unregistering the previous one.
    ///
    /// # Errors
    ///
    /// Fails when the device cannot unregister the previous view or register the new one.
    pub(super) fn hold(
        &mut self,
        device: &WgpuDevice,
        frame: wgpu::SurfaceTexture,
    ) -> Result<TextureViewId, RenderError> {
        if let Some(old) = self.frame_view.take() {
            device.destroy_texture_view(old)?;
        }
        let view = device.register_texture_view(&frame.texture, Some("Primary Swap Chain View"))?;
        self.frame_view = Some(view);
        self.frame = Some(frame);
        Ok(view)
    }

    /// Returns the frame held, if any.
    pub(super) fn frame(&self) -> Option<&wgpu::SurfaceTexture> {
        self.frame.as_ref()
    }

    /// Takes the frame held, to present it; its view stays registered.
    pub(super) fn take_frame(&mut self) -> Option<wgpu::SurfaceTexture> {
        self.frame.take()
    }

    /// Gives the frame back, and unregisters its view and the depth: the target starts over.
    ///
    /// Called before the surface goes: it cannot go while one of its frames is held.
    pub(super) fn release(&mut self, device: &WgpuDevice) {
        let released = std::mem::take(self);
        let depth_view = released.depth.map(|(_, view)| view);
        for view in released.frame_view.into_iter().chain(depth_view) {
            let _ = device.destroy_texture_view(view);
        }
        if let Some((texture, _)) = released.depth {
            let _ = device.destroy_texture(texture);
        }
    }
}
