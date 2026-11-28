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

//! What one material build made on the device, given back unless it succeeds.

use khora_core::renderer::api::resource::{BufferId, TextureId, TextureViewId};
use khora_core::renderer::GraphicsDevice;

use super::GPU_MATERIAL_SYNC;

/// What one material build made on the device, given back unless the build succeeds.
///
/// A build that stops half way leaks nothing, however many times it is tried.
pub(super) struct MaterialUploads<'a> {
    device: &'a dyn GraphicsDevice,
    textures: Vec<TextureId>,
    views: Vec<TextureViewId>,
    buffers: Vec<BufferId>,
    /// Set once the build succeeded: its material owns what was made.
    kept: bool,
}

impl<'a> MaterialUploads<'a> {
    /// Returns an empty record of the uploads to `device`.
    pub(super) fn new(device: &'a dyn GraphicsDevice) -> Self {
        Self {
            device,
            textures: Vec::new(),
            views: Vec::new(),
            buffers: Vec::new(),
            kept: false,
        }
    }

    /// Notes a texture this build made.
    pub(super) fn texture(&mut self, texture: TextureId) {
        self.textures.push(texture);
    }

    /// Notes a texture view this build made.
    pub(super) fn view(&mut self, view: TextureViewId) {
        self.views.push(view);
    }

    /// Notes a buffer this build made.
    pub(super) fn buffer(&mut self, buffer: BufferId) {
        self.buffers.push(buffer);
    }

    /// Hands what was made to the built material: nothing is given back.
    pub(super) fn keep(mut self) {
        self.kept = true;
    }
}

impl Drop for MaterialUploads<'_> {
    /// Gives back, views first, what a build that did not succeed made; errors are logged.
    fn drop(&mut self) {
        if self.kept {
            return;
        }
        for view in self.views.drain(..) {
            if let Err(e) = self.device.destroy_texture_view(view) {
                log::warn!("{GPU_MATERIAL_SYNC}: releasing a texture view failed: {e:?}");
            }
        }
        for texture in self.textures.drain(..) {
            if let Err(e) = self.device.destroy_texture(texture) {
                log::warn!("{GPU_MATERIAL_SYNC}: releasing a texture failed: {e:?}");
            }
        }
        for buffer in self.buffers.drain(..) {
            if let Err(e) = self.device.destroy_buffer(buffer) {
                log::warn!("{GPU_MATERIAL_SYNC}: releasing a buffer failed: {e:?}");
            }
        }
    }
}
