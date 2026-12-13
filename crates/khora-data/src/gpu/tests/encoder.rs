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

//! The recording device's command encoder: it records each render pass into
//! the device's log, and refuses the pass writing the mip level the device was
//! told to refuse.

use std::ops::Range;
use std::sync::{Arc, Mutex};

use khora_core::renderer::api::command::{
    BindGroupId, CommandBufferId, ComputePassDescriptor, LoadOp, RenderPassDescriptor,
};
use khora_core::renderer::api::pipeline::RenderPipelineId;
use khora_core::renderer::api::resource::{BufferId, IndexFormat};
use khora_core::renderer::traits::{
    CommandEncoder, ComputePass, GpuProfiler, RenderPass, RenderPassError,
};
use khora_core::sync::LockExt;

use super::device::{Log, PassAttachment, RecordedPass};

/// An encoder of the recording device, writing what it records into the device's log.
pub(super) struct RecordingEncoder {
    log: Arc<Mutex<Log>>,
    /// This encoder's index, in the order the device created its encoders.
    index: usize,
}

impl RecordingEncoder {
    /// An encoder recording into `log`, counted there as created.
    pub(super) fn new(log: Arc<Mutex<Log>>) -> Self {
        let index = {
            let mut recorded = log.lock_recovered();
            recorded.encoders += 1;
            recorded.encoders - 1
        };
        Self { log, index }
    }
}

impl CommandEncoder for RecordingEncoder {
    fn begin_render_pass<'e>(
        &'e mut self,
        descriptor: &RenderPassDescriptor<'e>,
    ) -> Result<Box<dyn RenderPass<'e> + 'e>, RenderPassError> {
        let mut log = self.log.lock_recovered();
        let attachments: Vec<PassAttachment> = descriptor
            .color_attachments
            .iter()
            .map(|attachment| PassAttachment {
                view: *attachment.view,
                base_mip_level: attachment.base_mip_level,
                cleared: matches!(attachment.ops.load, LoadOp::Clear(_)),
            })
            .collect();
        if let Some(refused) = attachments
            .iter()
            .position(|attachment| Some(attachment.base_mip_level) == log.refused_pass_level)
        {
            return Err(RenderPassError::UnknownColorView {
                index: refused,
                view: attachments[refused].view,
            });
        }
        log.passes.push(RecordedPass {
            encoder: self.index,
            attachments,
            pipelines: Vec::new(),
            bind_groups: Vec::new(),
            draws: Vec::new(),
        });
        let pass = log.passes.len() - 1;
        Ok(Box::new(RecordingPass {
            log: Arc::clone(&self.log),
            pass,
        }))
    }
    fn begin_compute_pass<'e>(
        &'e mut self,
        _descriptor: &ComputePassDescriptor<'e>,
    ) -> Box<dyn ComputePass<'e> + 'e> {
        unreachable!("the recorded work runs no compute pass")
    }
    fn begin_profiler_compute_pass<'e>(
        &'e mut self,
        _label: Option<&str>,
        _profiler: &'e dyn GpuProfiler,
        _pass_index: u32,
    ) -> Box<dyn ComputePass<'e> + 'e> {
        unreachable!("the recorded work runs no profiler pass")
    }
    fn copy_buffer_to_buffer(
        &mut self,
        _source: &BufferId,
        _source_offset: u64,
        _destination: &BufferId,
        _destination_offset: u64,
        _size: u64,
    ) {
        unreachable!("the recorded work copies no buffer")
    }
    fn copy_texture_to_texture(
        &mut self,
        _source: khora_core::renderer::api::resource::TextureId,
        _source_origin: khora_core::math::Origin3D,
        _destination: khora_core::renderer::api::resource::TextureId,
        _destination_origin: khora_core::math::Origin3D,
        _size: khora_core::math::Extent3D,
    ) {
        // A carry between UI atlas pages: accepted, its texels not kept.
    }
    fn finish(self: Box<Self>) -> Option<CommandBufferId> {
        let mut log = self.log.lock_recovered();
        let buffer = CommandBufferId(log.next() as u64);
        log.finished.push((self.index, buffer));
        Some(buffer)
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// A render pass of a [`RecordingEncoder`], writing what is set and drawn in it into the log.
struct RecordingPass {
    log: Arc<Mutex<Log>>,
    /// This pass's index in the log's passes.
    pass: usize,
}

impl RecordingPass {
    /// Records `what` into this pass's entry of the log.
    fn record(&self, what: impl FnOnce(&mut RecordedPass)) {
        let mut log = self.log.lock_recovered();
        what(&mut log.passes[self.pass]);
    }
}

impl RenderPass<'_> for RecordingPass {
    fn set_pipeline(&mut self, pipeline: &RenderPipelineId) {
        self.record(|pass| pass.pipelines.push(*pipeline));
    }
    fn set_bind_group(&mut self, index: u32, bind_group: &BindGroupId, _offsets: &[u32]) {
        self.record(|pass| pass.bind_groups.push((index, *bind_group)));
    }
    fn set_vertex_buffer(&mut self, _slot: u32, _buffer: &BufferId, _offset: u64) {
        unreachable!("the recorded passes draw from no vertex buffer")
    }
    fn set_index_buffer(&mut self, _buffer: &BufferId, _offset: u64, _format: IndexFormat) {
        unreachable!("the recorded passes draw from no index buffer")
    }
    fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
        self.record(|pass| pass.draws.push((vertices, instances)));
    }
    fn draw_indexed(&mut self, _indices: Range<u32>, _base_vertex: i32, _instances: Range<u32>) {
        unreachable!("the recorded passes draw from no index buffer")
    }
    fn set_viewport(&mut self, _x: f32, _y: f32, _w: f32, _h: f32, _near: f32, _far: f32) {}
    fn set_scissor_rect(&mut self, _x: u32, _y: u32, _width: u32, _height: u32) {}
}
