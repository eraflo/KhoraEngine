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

//! The render passes recorded through the encoders of a fake GPU.

use std::collections::BTreeMap;
use std::ops::Range;

use khora_core::math::LinearRgba;
use khora_core::renderer::api::command::{
    BindGroupId, CommandBufferId, LoadOp, Operations, RenderPassDescriptor,
};
use khora_core::renderer::api::pipeline::RenderPipelineId;
use khora_core::renderer::api::resource::{BufferId, TextureViewId};

/// A recorded render pass.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordedPass {
    /// The buffer of the encoder it was recorded through.
    pub buffer: CommandBufferId,
    /// Its name.
    pub label: String,
    /// Its colour attachments.
    pub colors: Vec<Attachment<LinearRgba>>,
    /// Its depth attachment.
    pub depth: Option<Attachment<f32>>,
    /// The pipelines set, in order.
    pub pipelines: Vec<RenderPipelineId>,
    /// The bind groups set, in order.
    pub bind_groups: Vec<SetBindGroup>,
    /// The vertex buffers set, in order.
    pub vertex_buffers: Vec<BufferId>,
    /// The index buffers set, in order.
    pub index_buffers: Vec<BufferId>,
    /// The draws, in order.
    pub draws: Vec<Draw>,
}

impl RecordedPass {
    /// Starts the pass `descriptor` opens in the encoder of `buffer`.
    pub(super) fn open(buffer: CommandBufferId, descriptor: &RenderPassDescriptor) -> Self {
        let colors = descriptor.color_attachments.iter();
        let depth = descriptor.depth_stencil_attachment.as_ref();
        Self {
            buffer,
            label: descriptor.label.unwrap_or_default().to_owned(),
            colors: colors
                .map(|color| Attachment {
                    view: *color.view,
                    mip_level: color.base_mip_level,
                    layer: color.base_array_layer,
                    start: Start::of(Some(&color.ops)),
                })
                .collect(),
            depth: depth.map(|depth| Attachment {
                view: *depth.view,
                mip_level: 0,
                layer: depth.base_array_layer,
                start: Start::of(depth.depth_ops.as_ref()),
            }),
            pipelines: Vec::new(),
            bind_groups: Vec::new(),
            vertex_buffers: Vec::new(),
            index_buffers: Vec::new(),
            draws: Vec::new(),
        }
    }

    /// Returns the views its colour attachments write.
    pub fn color_views(&self) -> Vec<TextureViewId> {
        self.colors.iter().map(|color| color.view).collect()
    }

    /// Returns the view its depth attachment writes.
    pub fn depth_view(&self) -> Option<TextureViewId> {
        self.depth.as_ref().map(|depth| depth.view)
    }

    /// Returns the bind group set last at `group`.
    pub fn bind_group(&self, group: u32) -> Option<BindGroupId> {
        let mut set = self.bind_groups.iter().rev();
        set.find(|set| set.group == group).map(|set| set.bind_group)
    }
}

/// What a pass is given to draw into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attachment<V> {
    /// The view written.
    pub view: TextureViewId,
    /// The mip level written.
    pub mip_level: u32,
    /// The layer written.
    pub layer: u32,
    /// What becomes of it as the pass starts.
    pub start: Start<V>,
}

/// What becomes of an attachment as its pass starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start<V> {
    /// It keeps what it held.
    Load,
    /// It is cleared to this value.
    Clear(V),
    /// The pass names no operation on it: it is read only.
    ReadOnly,
}

impl<V: Copy> Start<V> {
    /// Reads what `ops` says of the start of a pass.
    fn of(ops: Option<&Operations<V>>) -> Self {
        match ops.map(|ops| &ops.load) {
            Some(LoadOp::Load) => Self::Load,
            Some(LoadOp::Clear(value)) => Self::Clear(*value),
            None => Self::ReadOnly,
        }
    }
}

/// One bind group set in a pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetBindGroup {
    /// The index it was set at.
    pub group: u32,
    /// The bind group.
    pub bind_group: BindGroupId,
    /// Its dynamic offsets.
    pub offsets: Vec<u32>,
}

/// One draw, with what was bound when it was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draw {
    /// Its place among every draw the GPU recorded, from 0.
    pub seq: usize,
    /// Whether it reads an index buffer.
    pub indexed: bool,
    /// Its vertices, or its indices when it is indexed.
    pub vertices: Range<u32>,
    /// Its instances.
    pub instances: Range<u32>,
    /// The pipeline set last before it.
    pub pipeline: Option<RenderPipelineId>,
    /// The bind group set last at each index before it.
    pub groups: BTreeMap<u32, BindGroupId>,
}

impl Draw {
    /// Returns the bind group bound at `group`.
    ///
    /// # Panics
    ///
    /// Panics when none was.
    pub fn group(&self, group: u32) -> BindGroupId {
        let bound = self.groups.get(&group);
        *bound.unwrap_or_else(|| panic!("draw {} binds no group {group}: {self:?}", self.seq))
    }
}
