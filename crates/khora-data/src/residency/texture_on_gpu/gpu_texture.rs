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

//! [`GpuTexture`]: one form of a texture on the GPU, the view a material binds.

use khora_core::asset::Stored;
use khora_core::renderer::api::resource::{TextureFormat, TextureId, TextureViewId};

/// One form of a texture on the GPU: the texture and the view of it a material binds.
///
/// The base form owns its texture; a form derived from it is a view of the
/// base form's texture and owns only its view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuTexture {
    /// The texture the view is of.
    pub texture: TextureId,
    /// The view a material binds.
    pub view: TextureViewId,
    /// Whether this copy made the texture, and gives it back with its view.
    pub owns_texture: bool,
    /// The texture's format, which a view of another form reads it in the colour space of.
    pub format: TextureFormat,
}

impl Stored for GpuTexture {}
