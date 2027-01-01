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

//! The command encoder of a fake GPU, and its passes.

use std::any::Any;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use khora_core::math::{Extent3D, Origin3D};
use khora_core::renderer::api::command::{
    BindGroupId, CommandBufferId, ComputePassDescriptor, RenderPassDescriptor,
};
use khora_core::renderer::api::pipeline::{ComputePipelineId, RenderPipelineId};
use khora_core::renderer::api::resource::{BufferId, IndexFormat, TextureId, TextureViewId};
use khora_core::renderer::error::ResourceError;
use khora_core::renderer::traits::{
    CommandEncoder, ComputePass, GpuProfiler, RenderPass, RenderPassError,
};

use super::ask::Ask;
use super::event::{Event, TextureCopy};
use super::object::GpuKind;
use super::pass::{Draw, RecordedPass, SetBindGroup};
use super::Shared;

/// The number of the first command buffer: never 0, which a zeroed id would be.
const FIRST_BUFFER: u64 = 100;

/// An encoder, whose command buffer is known from the start.
pub(super) struct FakeEncoder {
    buffer: CommandBufferId,
    shared: Arc<Shared>,
}

impl FakeEncoder {
    /// Opens an encoder writing in `shared`.
    pub(super) fn open(shared: &Arc<Shared>) -> Self {
        let opened = shared.opened.fetch_add(1, Ordering::SeqCst) as u64;
        let buffer = CommandBufferId(FIRST_BUFFER + opened);
        shared.note(Event::Opened(buffer));
        Self {
            buffer,
            shared: Arc::clone(shared),
        }
    }

    /// Checks that a pass may write `view`.
    fn attach(&self, view: TextureViewId) -> Result<(), ResourceError> {
        self.shared.usable(GpuKind::TextureView, view.0)?;
        self.shared.check(Ask::Attach(view))
    }

    /// Opens a compute pass.
    fn compute(&self) -> Box<FakeComputePass> {
        Box::new(FakeComputePass {
            buffer: self.buffer,
            shared: Arc::clone(&self.shared),
        })
    }
}

impl CommandEncoder for FakeEncoder {
    fn begin_render_pass<'encoder>(
        &'encoder mut self,
        descriptor: &RenderPassDescriptor<'encoder>,
    ) -> Result<Box<dyn RenderPass<'encoder> + 'encoder>, RenderPassError> {
        let pass = RecordedPass::open(self.buffer, descriptor);
        for (index, view) in pass.color_views().into_iter().enumerate() {
            (self.attach(view)).map_err(|_| RenderPassError::UnknownColorView { index, view })?;
        }
        if let Some(view) = pass.depth_view() {
            (self.attach(view)).map_err(|_| RenderPassError::UnknownDepthView { view })?;
        }
        if self.shared.check(Ask::Pass(&pass)).is_err() {
            let view = pass.color_views().first().copied();
            return Err(match (view, pass.depth_view()) {
                (Some(view), _) => RenderPassError::UnknownColorView { index: 0, view },
                (None, Some(view)) => RenderPassError::UnknownDepthView { view },
                (None, None) => panic!("a refused pass has an attachment: {pass:?}"),
            });
        }
        Ok(Box::new(FakeRenderPass {
            pass,
            groups: BTreeMap::new(),
            shared: Arc::clone(&self.shared),
        }))
    }

    fn begin_compute_pass<'encoder>(
        &'encoder mut self,
        _descriptor: &ComputePassDescriptor<'encoder>,
    ) -> Box<dyn ComputePass<'encoder> + 'encoder> {
        self.compute()
    }

    fn begin_profiler_compute_pass<'encoder>(
        &'encoder mut self,
        _label: Option<&str>,
        _profiler: &'encoder dyn GpuProfiler,
        _pass_index: u32,
    ) -> Box<dyn ComputePass<'encoder> + 'encoder> {
        self.compute()
    }

    fn copy_buffer_to_buffer(
        &mut self,
        source: &BufferId,
        _source_offset: u64,
        destination: &BufferId,
        _destination_offset: u64,
        _size: u64,
    ) {
        for buffer in [source, destination] {
            self.shared.recordable(GpuKind::Buffer, buffer.0);
        }
    }

    fn copy_texture_to_texture(
        &mut self,
        source: TextureId,
        source_origin: Origin3D,
        destination: TextureId,
        destination_origin: Origin3D,
        size: Extent3D,
    ) {
        for texture in [source, destination] {
            self.shared.recordable(GpuKind::Texture, texture.0);
        }
        self.shared.note(Event::Copied(TextureCopy {
            buffer: self.buffer,
            source,
            source_origin,
            destination,
            destination_origin,
            size,
        }));
    }

    fn finish(self: Box<Self>) -> Option<CommandBufferId> {
        if self.shared.unfinishable.load(Ordering::SeqCst) {
            return None;
        }
        self.shared.note(Event::Finished(self.buffer));
        Some(self.buffer)
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// A render pass, noted once it is closed.
struct FakeRenderPass {
    pass: RecordedPass,
    /// The bind group set last at each index.
    groups: BTreeMap<u32, BindGroupId>,
    shared: Arc<Shared>,
}

impl FakeRenderPass {
    /// Records a draw, with what is bound now.
    fn record(&mut self, indexed: bool, vertices: Range<u32>, instances: Range<u32>) {
        self.pass.draws.push(Draw {
            seq: self.shared.draws.fetch_add(1, Ordering::SeqCst),
            indexed,
            vertices,
            instances,
            pipeline: self.pass.pipelines.last().copied(),
            groups: self.groups.clone(),
        });
    }
}

impl Drop for FakeRenderPass {
    fn drop(&mut self) {
        self.shared.note(Event::Drew(self.pass.clone()));
    }
}

impl RenderPass<'_> for FakeRenderPass {
    fn set_pipeline(&mut self, pipeline: &RenderPipelineId) {
        (self.shared).recordable(GpuKind::RenderPipeline, pipeline.0);
        self.pass.pipelines.push(*pipeline);
    }

    fn set_bind_group(&mut self, index: u32, bind_group: &BindGroupId, dynamic_offsets: &[u32]) {
        (self.shared).recordable(GpuKind::BindGroup, bind_group.0);
        self.groups.insert(index, *bind_group);
        self.pass.bind_groups.push(SetBindGroup {
            group: index,
            bind_group: *bind_group,
            offsets: dynamic_offsets.to_vec(),
        });
    }

    fn set_vertex_buffer(&mut self, _slot: u32, buffer: &BufferId, _offset: u64) {
        self.shared.recordable(GpuKind::Buffer, buffer.0);
        self.pass.vertex_buffers.push(*buffer);
    }

    fn set_index_buffer(&mut self, buffer: &BufferId, _offset: u64, _format: IndexFormat) {
        self.shared.recordable(GpuKind::Buffer, buffer.0);
        self.pass.index_buffers.push(*buffer);
    }

    fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
        self.record(false, vertices, instances);
    }

    fn draw_indexed(&mut self, indices: Range<u32>, _base_vertex: i32, instances: Range<u32>) {
        self.record(true, indices, instances);
    }

    fn set_viewport(&mut self, _x: f32, _y: f32, _width: f32, _height: f32, _min: f32, _max: f32) {}

    fn set_scissor_rect(&mut self, _x: u32, _y: u32, _width: u32, _height: u32) {}
}

/// A compute pass.
struct FakeComputePass {
    buffer: CommandBufferId,
    shared: Arc<Shared>,
}

impl ComputePass<'_> for FakeComputePass {
    fn set_pipeline(&mut self, pipeline: &ComputePipelineId) {
        (self.shared).recordable(GpuKind::ComputePipeline, pipeline.0 as usize);
    }

    fn set_bind_group(&mut self, _index: u32, bind_group: &BindGroupId, _offsets: &[u32]) {
        (self.shared).recordable(GpuKind::BindGroup, bind_group.0);
    }

    fn dispatch_workgroups(&mut self, x: u32, y: u32, z: u32) {
        self.shared.note(Event::Dispatched(self.buffer, (x, y, z)));
    }
}
