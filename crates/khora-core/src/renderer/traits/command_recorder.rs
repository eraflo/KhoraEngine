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

use crate::math::{Extent3D, Origin3D};
use crate::renderer::api::command::{
    BindGroupId, CommandBufferId, ComputePassDescriptor, RenderPassDescriptor,
};
use crate::renderer::api::pipeline::{ComputePipelineId, RenderPipelineId};
use crate::renderer::api::resource::{BufferId, IndexFormat, TextureId};
use crate::renderer::traits::{GpuProfiler, RenderPassError};
use std::any::Any;
use std::ops::Range;

/// A trait representing an active render pass, used for recording drawing commands.
///
/// A `RenderPass` object is obtained from a [`CommandEncoder`] and provides methods
/// to set pipeline state (e.g., pipeline, vertex/index buffers) and issue draw calls.
///
/// The `'pass` lifetime ensures that the pass object cannot outlive the [`CommandEncoder`]
/// that created it, and that any resources bound to it (like buffers) also live long enough.
pub trait RenderPass<'pass> {
    /// Sets the active render pipeline for subsequent draw calls.
    fn set_pipeline(&mut self, pipeline: &'pass RenderPipelineId);

    /// Binds a bind group to a specific binding slot.
    ///
    /// # Arguments
    /// * `index` - The bind group index (must match shader @group(N) declarations)
    /// * `bind_group` - The bind group to bind
    /// * `dynamic_offsets` - Optional dynamic offsets if the bind group layout specifies dynamic entries
    fn set_bind_group(
        &mut self,
        index: u32,
        bind_group: &'pass BindGroupId,
        dynamic_offsets: &[u32],
    );

    /// Binds a vertex buffer to a specific slot.
    fn set_vertex_buffer(&mut self, slot: u32, buffer: &'pass BufferId, offset: u64);

    /// Binds an index buffer for indexed drawing.
    fn set_index_buffer(&mut self, buffer: &'pass BufferId, offset: u64, index_format: IndexFormat);

    /// Records a non-indexed draw call.
    fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>);

    /// Records an indexed draw call.
    fn draw_indexed(&mut self, indices: Range<u32>, base_vertex: i32, instances: Range<u32>);

    /// Sets the viewport for subsequent draw calls.
    fn set_viewport(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        min_depth: f32,
        max_depth: f32,
    );

    /// Sets the scissor rectangle for subsequent draw calls.
    fn set_scissor_rect(&mut self, x: u32, y: u32, width: u32, height: u32);
}

/// A trait representing an active compute pass, used for recording dispatch commands.
///
/// A `ComputePass` object is obtained from a [`CommandEncoder`] and provides methods
/// to set the compute pipeline, bind resources, and dispatch workgroups.
///
/// The `'pass` lifetime ensures that the pass object cannot outlive the [`CommandEncoder`]
/// that created it, and that any resources bound to it also live long enough.
pub trait ComputePass<'pass> {
    /// Sets the active compute pipeline for subsequent dispatch calls.
    ///
    /// # Arguments
    /// * `pipeline` - The compute pipeline to use
    fn set_pipeline(&mut self, pipeline: &'pass ComputePipelineId);

    /// Binds a bind group to a specific binding slot.
    ///
    /// # Arguments
    /// * `index` - The bind group index (must match shader @group(N) declarations)
    /// * `bind_group` - The bind group to bind
    /// * `dynamic_offsets` - Optional dynamic offsets if the bind group layout specifies dynamic entries
    fn set_bind_group(
        &mut self,
        index: u32,
        bind_group: &'pass BindGroupId,
        dynamic_offsets: &[u32],
    );

    /// Dispatches compute workgroups.
    ///
    /// The total number of invocations is `(x * y * z) * workgroup_size` where
    /// `workgroup_size` is defined in the compute shader with `@workgroup_size`.
    ///
    /// # Arguments
    /// * `x` - Number of workgroups in the X dimension
    /// * `y` - Number of workgroups in the Y dimension
    /// * `z` - Number of workgroups in the Z dimension
    fn dispatch_workgroups(&mut self, x: u32, y: u32, z: u32);
}

/// A trait for an object that records a sequence of GPU commands.
///
/// A `CommandEncoder` is the main tool for building a [`CommandBufferId`]. It creates
/// render and compute passes, and can also record commands that happen outside of a
/// pass, such as buffer copies.
///
/// The encoder is a stateful object; its lifetime (`'encoder`) is tied to the
/// passes it creates.
pub trait CommandEncoder {
    /// Begins a render pass over the descriptor's attachments, returning the pass to record into.
    ///
    /// The returned `RenderPass` object borrows the encoder mutably, so only one
    /// pass can be active at a time. When the `RenderPass` object is dropped,
    /// the pass is ended.
    ///
    /// Every attachment's view is checked before anything is recorded: the pass
    /// is begun whole or not at all, never with an attachment left out.
    ///
    /// # Errors
    ///
    /// A [`RenderPassError`] naming the first attachment, in the order colour
    /// views and their resolve targets then depth, whose view the device does
    /// not hold (destroyed, or never made). Nothing is recorded.
    fn begin_render_pass<'encoder>(
        &'encoder mut self,
        descriptor: &RenderPassDescriptor<'encoder>,
    ) -> Result<Box<dyn RenderPass<'encoder> + 'encoder>, RenderPassError>;

    /// Begins a new compute pass, returning a mutable `ComputePass` object.
    fn begin_compute_pass<'encoder>(
        &'encoder mut self,
        descriptor: &ComputePassDescriptor<'encoder>,
    ) -> Box<dyn ComputePass<'encoder> + 'encoder>;

    /// Begins a special-purpose compute pass exclusively for profiler timestamps.
    /// The implementation of this method will handle the backend-specific query details.
    fn begin_profiler_compute_pass<'encoder>(
        &'encoder mut self,
        label: Option<&str>,
        profiler: &'encoder dyn GpuProfiler,
        pass_index: u32,
    ) -> Box<dyn ComputePass<'encoder> + 'encoder>;

    /// Records a command to copy data from one buffer to another on the GPU.
    fn copy_buffer_to_buffer(
        &mut self,
        source: &BufferId,
        source_offset: u64,
        destination: &BufferId,
        destination_offset: u64,
        size: u64,
    );

    /// Records a copy of a `size` region of mip level 0 from one texture to another.
    ///
    /// The region starts at `source_origin` in `source` and lands at
    /// `destination_origin` in `destination`; `source` is made with `COPY_SRC`,
    /// `destination` with `COPY_DST`, both in the same format.
    fn copy_texture_to_texture(
        &mut self,
        source: TextureId,
        source_origin: Origin3D,
        destination: TextureId,
        destination_origin: Origin3D,
        size: Extent3D,
    );
    /// Finalizes the command recording and returns a handle to the resulting command buffer.
    ///
    /// This method consumes the encoder. The returned [`CommandBufferId`] can then
    /// be submitted to the `GraphicsDevice`'s command queue.
    ///
    /// Returns `None` when the underlying backend's pending-buffer registry
    /// is unrecoverable (e.g. a poisoned mutex from a prior panic). Callers
    /// MUST treat `None` as a backend failure and skip the corresponding
    /// submission rather than crashing the frame loop.
    fn finish(self: Box<Self>) -> Option<CommandBufferId>;

    /// Returns a mutable reference to the underlying trait object as `Any`.
    fn as_any_mut(&mut self) -> &mut dyn Any;
}
