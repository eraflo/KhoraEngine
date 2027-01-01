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

//! What a fake GPU notes.

use khora_core::math::{Extent3D, Origin3D};
use khora_core::renderer::api::command::CommandBufferId;
use khora_core::renderer::api::resource::{BufferId, TextureId};

use super::object::{GpuKind, GpuObject};
use super::pass::RecordedPass;

/// One thing done on a fake GPU, in the order it was asked.
#[derive(Debug, Clone)]
pub enum Event {
    /// An object was made.
    Made(Made),
    /// An object of this kind was refused.
    Refused(GpuKind),
    /// A pipeline was rebuilt in place.
    Replaced(Made),
    /// An object was asked to be destroyed, held or not.
    Destroyed(GpuKind, usize),
    /// Bytes were written in a buffer.
    Wrote(Write),
    /// Texels were written in a texture.
    Uploaded(Upload),
    /// An encoder was opened, for this command buffer.
    Opened(CommandBufferId),
    /// A render pass was closed.
    Drew(RecordedPass),
    /// A compute pass of this command buffer dispatched these workgroups.
    Dispatched(CommandBufferId, (u32, u32, u32)),
    /// Texels were told to be copied between two textures.
    Copied(TextureCopy),
    /// An encoder was finished, into this command buffer.
    Finished(CommandBufferId),
    /// A command buffer was submitted.
    Submitted(CommandBufferId),
}

/// An object a fake GPU made.
#[derive(Debug, Clone)]
pub struct Made {
    /// Its number; the ids of a kind are made of it.
    pub id: usize,
    /// Its name, empty when it has none.
    pub label: String,
    /// The object, as it was asked for.
    pub object: GpuObject,
}

impl Made {
    /// Returns the kind of the object.
    pub fn kind(&self) -> GpuKind {
        self.object.kind()
    }

    /// Returns the bytes a buffer holds, 0 for any other object.
    pub fn size(&self) -> u64 {
        match self.object {
            GpuObject::Buffer { size, .. } => size,
            _ => 0,
        }
    }
}

/// Bytes written in a buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Write {
    /// The buffer.
    pub buffer: BufferId,
    /// Where they start in it.
    pub offset: u64,
    /// The bytes.
    pub data: Vec<u8>,
}

/// Texels written in a texture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upload {
    /// The texture.
    pub texture: TextureId,
    /// Where they start in it.
    pub origin: Origin3D,
    /// The region written.
    pub size: Extent3D,
    /// The bytes one row takes.
    pub bytes_per_row: Option<u32>,
    /// The texels, row after row.
    pub data: Vec<u8>,
}

/// Texels copied from a texture to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextureCopy {
    /// The buffer of the encoder it was recorded through.
    pub buffer: CommandBufferId,
    /// The texture read.
    pub source: TextureId,
    /// Where the region starts in it.
    pub source_origin: Origin3D,
    /// The texture written.
    pub destination: TextureId,
    /// Where the region starts in it.
    pub destination_origin: Origin3D,
    /// The region copied.
    pub size: Extent3D,
}
