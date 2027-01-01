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

//! What a fake GPU is asked, and may be told to refuse.

use khora_core::renderer::api::resource::{BufferId, TextureId, TextureViewId};

use super::object::{GpuKind, GpuObject};
use super::pass::RecordedPass;

/// What a fake GPU is asked, and may refuse.
#[derive(Debug, Clone, Copy)]
pub enum Ask<'a> {
    /// To make an object of this name.
    Make(&'a str, &'a GpuObject),
    /// To rebuild this pipeline in place.
    Replace(GpuKind, usize),
    /// To write bytes in this buffer.
    WriteBuffer(BufferId),
    /// To write texels in this texture.
    WriteTexture(TextureId),
    /// To write this view in a render pass, as a colour or as the depth.
    Attach(TextureViewId),
    /// To open this render pass.
    Pass(&'a RecordedPass),
}

impl Ask<'_> {
    /// Returns whether it asks to make an object of one of `kinds`.
    pub fn makes(&self, kinds: &[GpuKind]) -> bool {
        matches!(self, Self::Make(_, object) if kinds.contains(&object.kind()))
    }
}
