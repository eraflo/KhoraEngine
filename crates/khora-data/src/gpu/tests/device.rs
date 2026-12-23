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

//! A graphics device that records what the projection, the uploads and the
//! eviction ask of it — resources, render passes, submissions — so their
//! effect on GPU resources is readable without a GPU.

use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use khora_core::gpu::DeviceCaps;
use khora_core::math::dimension::{Extent3D, Origin3D};
use khora_core::renderer::api::command::{
    BindGroupDescriptor, BindGroupId, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindGroupLayoutId, BindingResource, CommandBufferId,
};
use khora_core::renderer::api::device::GraphicsAdapterInfo;
use khora_core::renderer::api::pipeline::{
    ComputePipelineDescriptor, ComputePipelineId, ComputePipelineSpec, LayoutKey,
    PipelineLayoutDescriptor, PipelineLayoutId, PipelineSpec, RenderPipelineDescriptor,
    RenderPipelineId,
};
use khora_core::renderer::api::resource::{
    BufferDescriptor, BufferId, SamplerDescriptor, SamplerId, TextureDescriptor, TextureFormat,
    TextureId, TextureUsage, TextureViewDescriptor, TextureViewId,
};
use khora_core::renderer::api::shader::{ShaderModuleDescriptor, ShaderModuleId, ShaderVariantKey};
use khora_core::renderer::error::{RenderError, ResourceError};
use khora_core::renderer::traits::{CommandEncoder, GraphicsDevice, PipelineSystem};
use khora_core::sync::LockExt;

use super::encoder::RecordingEncoder;

/// The layout every material bind group is made on, as [`LayoutOnlyPipelines`] gives it.
pub(crate) const MATERIAL_LAYOUT: BindGroupLayoutId = BindGroupLayoutId(0);

/// The layout every inline layout is, as [`LayoutOnlyPipelines`] gives it.
pub(crate) const INLINE_LAYOUT: BindGroupLayoutId = BindGroupLayoutId(1);

/// The pipeline every render pipeline is, as [`LayoutOnlyPipelines`] gives it.
pub(crate) const ANY_PIPELINE: RenderPipelineId = RenderPipelineId(1);

/// One texture the device created.
#[derive(Debug, Clone)]
pub(crate) struct CreatedTexture {
    pub id: TextureId,
    pub format: TextureFormat,
    pub size: Extent3D,
    /// How many mip levels it holds.
    pub mip_level_count: u32,
    /// What it may be used as.
    pub usage: TextureUsage,
    /// The formats its views may take besides its own.
    pub view_formats: Vec<TextureFormat>,
}

/// One texture view the device created: the texture it is of, the format it
/// asked, if any, and the mip levels it covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CreatedView {
    pub view: TextureViewId,
    pub texture: TextureId,
    pub format: Option<TextureFormat>,
    /// The first mip level it covers.
    pub base_mip_level: u32,
    /// How many levels it covers; `None`, every level from its first.
    pub mip_level_count: Option<u32>,
}

/// One bind group the device created: the layout it is on and its entries.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CreatedBindGroup {
    pub id: BindGroupId,
    pub layout: BindGroupLayoutId,
    pub entries: Vec<BoundEntry>,
}

/// One colour attachment of a recorded render pass: the view and the mip level written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PassAttachment {
    pub view: TextureViewId,
    /// The mip level of the view's texture the pass writes.
    pub base_mip_level: u32,
    /// Whether the pass clears the attachment before drawing.
    pub cleared: bool,
}

/// One render pass recorded on an encoder of the device, with what was set and drawn in it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RecordedPass {
    /// The encoder it was recorded on, in the order the encoders were created.
    pub encoder: usize,
    pub attachments: Vec<PassAttachment>,
    /// Every pipeline set, in order.
    pub pipelines: Vec<RenderPipelineId>,
    /// Every bind group set, with the index it was set at, in order.
    pub bind_groups: Vec<(u32, BindGroupId)>,
    /// Every draw: its vertices and its instances.
    pub draws: Vec<(Range<u32>, Range<u32>)>,
}

/// One call the device was asked, in the order asked: a submission or a destruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Call {
    Submit(CommandBufferId),
    Destroy(Destroyed),
}

/// One resource the device was asked to destroy, in the order it was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Destroyed {
    Buffer(BufferId),
    Texture(TextureId),
    View(TextureViewId),
    BindGroup(BindGroupId),
}

/// One bind group entry the device was handed: its binding and, for a texture
/// view, which view.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BoundEntry {
    pub binding: u32,
    pub view: Option<TextureViewId>,
}

/// Everything the device and its encoders recorded, shared between them.
#[derive(Debug, Default)]
pub(super) struct Log {
    next_id: usize,
    buffers_with_data: Vec<(BufferId, Vec<u8>)>,
    textures: Vec<CreatedTexture>,
    views: Vec<CreatedView>,
    bind_groups: Vec<CreatedBindGroup>,
    destroyed_buffers: Vec<BufferId>,
    destroyed_textures: Vec<TextureId>,
    destroyed_views: Vec<TextureViewId>,
    destroyed_bind_groups: Vec<BindGroupId>,
    destroyed: Vec<Destroyed>,
    samplers: Vec<SamplerId>,
    /// How many encoders were created.
    pub(super) encoders: usize,
    /// The command buffer each finished encoder gave, with that encoder.
    pub(super) finished: Vec<(usize, CommandBufferId)>,
    pub(super) passes: Vec<RecordedPass>,
    submitted: Vec<CommandBufferId>,
    calls: Vec<Call>,
    /// The mip level whose render pass the encoders refuse, if any.
    pub(super) refused_pass_level: Option<u32>,
}

impl Log {
    pub(super) fn next(&mut self) -> usize {
        self.next_id += 1;
        self.next_id
    }

    fn destroy(&mut self, what: Destroyed) {
        self.destroyed.push(what);
        self.calls.push(Call::Destroy(what));
    }
}

/// Records every resource created and destroyed, every render pass its
/// encoders record and every submission.
///
/// Creation succeeds, but for a sampler while told to refuse them
/// (`refuse_samplers`), a texture write or a view while told to refuse them
/// (`refuse_texture_writes`, `refuse_views`), the render pass writing one mip
/// level (`refuse_pass_writing`), and a texture with view formats on a device
/// that has none (`without_view_formats`).
#[derive(Debug, Default)]
pub(crate) struct RecordingDevice {
    log: Arc<Mutex<Log>>,
    refuse_samplers: AtomicBool,
    refuse_texture_writes: AtomicBool,
    refuse_views: AtomicBool,
    /// Whether the device cannot view a texture in another format than its
    /// own, as an OpenGL or WebGL backend cannot.
    no_view_formats: bool,
}

impl RecordingDevice {
    /// A recording device that cannot view a texture in another format than its own.
    ///
    /// Its caps say so, and it refuses a texture asking for view formats.
    pub fn without_view_formats() -> Self {
        Self {
            no_view_formats: true,
            ..Self::default()
        }
    }

    /// The bytes of every buffer created with data, in creation order.
    pub fn buffers_with_data(&self) -> Vec<Vec<u8>> {
        self.log
            .lock_recovered()
            .buffers_with_data
            .iter()
            .map(|(_, bytes)| bytes.clone())
            .collect()
    }

    /// The bytes the buffer `buffer` was created with, if it was created with data.
    pub fn data_of(&self, buffer: BufferId) -> Option<Vec<u8>> {
        self.log
            .lock_recovered()
            .buffers_with_data
            .iter()
            .find(|(id, _)| *id == buffer)
            .map(|(_, bytes)| bytes.clone())
    }

    /// Returns how many buffers were created holding exactly `bytes`.
    pub fn uploads_of(&self, bytes: &[u8]) -> usize {
        self.log
            .lock_recovered()
            .buffers_with_data
            .iter()
            .filter(|(_, data)| data.as_slice() == bytes)
            .count()
    }

    /// Every buffer destroyed, in order.
    pub fn destroyed_buffers(&self) -> Vec<BufferId> {
        self.log.lock_recovered().destroyed_buffers.clone()
    }

    /// Every texture created, in creation order.
    pub fn textures(&self) -> Vec<CreatedTexture> {
        self.log.lock_recovered().textures.clone()
    }

    /// The texture a view was created on.
    pub fn texture_of_view(&self, view: TextureViewId) -> Option<TextureId> {
        self.view(view).map(|created| created.texture)
    }

    /// The view `view` as it was created, if this device created it.
    pub fn view(&self, view: TextureViewId) -> Option<CreatedView> {
        self.log
            .lock_recovered()
            .views
            .iter()
            .find(|created| created.view == view)
            .copied()
    }

    /// Every texture view created, in creation order.
    pub fn views(&self) -> Vec<CreatedView> {
        self.log.lock_recovered().views.clone()
    }

    /// The entries of every bind group created, in creation order.
    pub fn bind_groups(&self) -> Vec<Vec<BoundEntry>> {
        self.log
            .lock_recovered()
            .bind_groups
            .iter()
            .map(|group| group.entries.clone())
            .collect()
    }

    /// Every bind group created, in creation order.
    pub fn created_bind_groups(&self) -> Vec<CreatedBindGroup> {
        self.log.lock_recovered().bind_groups.clone()
    }

    /// The entries of every bind group created on `layout`, in creation order.
    pub fn bind_groups_on(&self, layout: BindGroupLayoutId) -> Vec<Vec<BoundEntry>> {
        self.log
            .lock_recovered()
            .bind_groups
            .iter()
            .filter(|group| group.layout == layout)
            .map(|group| group.entries.clone())
            .collect()
    }

    /// Every render pass recorded on the device's encoders, in the order begun.
    pub fn passes(&self) -> Vec<RecordedPass> {
        self.log.lock_recovered().passes.clone()
    }

    /// Returns how many command encoders were created.
    pub fn encoders(&self) -> usize {
        self.log.lock_recovered().encoders
    }

    /// The command buffer each finished encoder gave, with that encoder's index.
    pub fn finished(&self) -> Vec<(usize, CommandBufferId)> {
        self.log.lock_recovered().finished.clone()
    }

    /// Every command buffer submitted, in order.
    pub fn submitted(&self) -> Vec<CommandBufferId> {
        self.log.lock_recovered().submitted.clone()
    }

    /// Every submission and destruction, in the order the device was asked.
    pub fn calls(&self) -> Vec<Call> {
        self.log.lock_recovered().calls.clone()
    }

    pub fn destroyed_textures(&self) -> Vec<TextureId> {
        self.log.lock_recovered().destroyed_textures.clone()
    }

    pub fn destroyed_views(&self) -> Vec<TextureViewId> {
        self.log.lock_recovered().destroyed_views.clone()
    }

    /// Every bind group destroyed, in order.
    pub fn destroyed_bind_groups(&self) -> Vec<BindGroupId> {
        self.log.lock_recovered().destroyed_bind_groups.clone()
    }

    /// Every resource destroyed, of any kind, in the order the device was asked.
    pub fn destroyed(&self) -> Vec<Destroyed> {
        self.log.lock_recovered().destroyed.clone()
    }

    /// Returns how many resources the device created: buffers, textures, views and bind groups.
    pub fn created_count(&self) -> usize {
        let log = self.log.lock_recovered();
        log.buffers_with_data.len() + log.textures.len() + log.views.len() + log.bind_groups.len()
    }

    /// Every sampler created, in creation order.
    pub fn samplers(&self) -> Vec<SamplerId> {
        self.log.lock_recovered().samplers.clone()
    }

    /// Makes the device refuse every sampler (`true`) or accept them again.
    pub fn refuse_samplers(&self, refuse: bool) {
        self.refuse_samplers.store(refuse, Ordering::Relaxed);
    }

    /// Makes the device refuse every texture write (`true`) or accept them again.
    pub fn refuse_texture_writes(&self, refuse: bool) {
        self.refuse_texture_writes.store(refuse, Ordering::Relaxed);
    }

    /// Makes the device refuse every texture view (`true`) or accept them again.
    pub fn refuse_views(&self, refuse: bool) {
        self.refuse_views.store(refuse, Ordering::Relaxed);
    }

    /// Makes the device's encoders refuse the render pass writing mip level `level`.
    pub fn refuse_pass_writing(&self, level: u32) {
        self.log.lock_recovered().refused_pass_level = Some(level);
    }

    /// The refusal the device answers a refused call with.
    fn refusal() -> ResourceError {
        ResourceError::BackendError("refused".into())
    }
}

impl GraphicsDevice for RecordingDevice {
    fn create_shader_module(
        &self,
        _d: &ShaderModuleDescriptor,
    ) -> Result<ShaderModuleId, ResourceError> {
        unreachable!("the material projection compiles no shader")
    }
    fn destroy_shader_module(&self, _id: ShaderModuleId) -> Result<(), ResourceError> {
        unreachable!("the material projection compiles no shader")
    }
    fn create_render_pipeline(
        &self,
        _d: &RenderPipelineDescriptor,
    ) -> Result<RenderPipelineId, ResourceError> {
        unreachable!("the material projection builds no pipeline")
    }
    fn replace_render_pipeline(
        &self,
        _id: RenderPipelineId,
        _d: &RenderPipelineDescriptor,
    ) -> Result<(), ResourceError> {
        unreachable!("the material projection builds no pipeline")
    }
    fn create_pipeline_layout(
        &self,
        _d: &PipelineLayoutDescriptor,
    ) -> Result<PipelineLayoutId, ResourceError> {
        unreachable!("the material projection builds no pipeline")
    }
    fn destroy_render_pipeline(&self, _id: RenderPipelineId) -> Result<(), ResourceError> {
        unreachable!("the material projection builds no pipeline")
    }
    fn create_compute_pipeline(
        &self,
        _d: &ComputePipelineDescriptor,
    ) -> Result<ComputePipelineId, ResourceError> {
        unreachable!("the material projection builds no pipeline")
    }
    fn replace_compute_pipeline(
        &self,
        _id: ComputePipelineId,
        _d: &ComputePipelineDescriptor,
    ) -> Result<(), ResourceError> {
        unreachable!("the material projection builds no pipeline")
    }
    fn destroy_compute_pipeline(&self, _id: ComputePipelineId) -> Result<(), ResourceError> {
        unreachable!("the material projection builds no pipeline")
    }
    fn create_bind_group_layout(
        &self,
        _d: &BindGroupLayoutDescriptor,
    ) -> Result<BindGroupLayoutId, ResourceError> {
        let id = self.log.lock_recovered().next();
        Ok(BindGroupLayoutId(id))
    }
    fn create_bind_group(&self, d: &BindGroupDescriptor) -> Result<BindGroupId, ResourceError> {
        let entries: Vec<BoundEntry> = d
            .entries
            .iter()
            .map(|entry| BoundEntry {
                binding: entry.binding,
                view: match entry.resource {
                    BindingResource::TextureView(view) => Some(view),
                    _ => None,
                },
            })
            .collect();
        let mut log = self.log.lock_recovered();
        let id = BindGroupId(log.next());
        log.bind_groups.push(CreatedBindGroup {
            id,
            layout: d.layout,
            entries,
        });
        Ok(id)
    }
    fn destroy_bind_group_layout(&self, _id: BindGroupLayoutId) -> Result<(), ResourceError> {
        Ok(())
    }
    fn destroy_bind_group(&self, id: BindGroupId) -> Result<(), ResourceError> {
        let mut log = self.log.lock_recovered();
        log.destroyed_bind_groups.push(id);
        log.destroy(Destroyed::BindGroup(id));
        Ok(())
    }
    fn create_buffer(&self, _d: &BufferDescriptor) -> Result<BufferId, ResourceError> {
        let id = self.log.lock_recovered().next();
        Ok(BufferId(id))
    }
    fn create_buffer_with_data(
        &self,
        _d: &BufferDescriptor,
        data: &[u8],
    ) -> Result<BufferId, ResourceError> {
        let mut log = self.log.lock_recovered();
        let id = BufferId(log.next());
        log.buffers_with_data.push((id, data.to_vec()));
        Ok(id)
    }
    fn destroy_buffer(&self, id: BufferId) -> Result<(), ResourceError> {
        let mut log = self.log.lock_recovered();
        log.destroyed_buffers.push(id);
        log.destroy(Destroyed::Buffer(id));
        Ok(())
    }
    fn write_buffer(&self, _id: BufferId, _offset: u64, _data: &[u8]) -> Result<(), ResourceError> {
        Ok(())
    }
    fn write_buffer_async<'a>(
        &'a self,
        _id: BufferId,
        _offset: u64,
        _data: &'a [u8],
    ) -> Box<dyn std::future::Future<Output = Result<(), ResourceError>> + Send + 'static> {
        Box::new(std::future::ready(Ok(())))
    }
    fn create_texture(&self, d: &TextureDescriptor) -> Result<TextureId, ResourceError> {
        if self.no_view_formats && !d.view_formats.is_empty() {
            return Err(ResourceError::BackendError(
                "this device has no view formats".into(),
            ));
        }
        let mut log = self.log.lock_recovered();
        let id = TextureId(log.next());
        log.textures.push(CreatedTexture {
            id,
            format: d.format,
            size: d.size,
            mip_level_count: d.mip_level_count,
            usage: d.usage,
            view_formats: d.view_formats.to_vec(),
        });
        Ok(id)
    }
    fn destroy_texture(&self, id: TextureId) -> Result<(), ResourceError> {
        let mut log = self.log.lock_recovered();
        log.destroyed_textures.push(id);
        log.destroy(Destroyed::Texture(id));
        Ok(())
    }
    fn write_texture(
        &self,
        _id: TextureId,
        _data: &[u8],
        _bytes_per_row: Option<u32>,
        _offset: Origin3D,
        _size: Extent3D,
    ) -> Result<(), ResourceError> {
        if self.refuse_texture_writes.load(Ordering::Relaxed) {
            return Err(Self::refusal());
        }
        Ok(())
    }
    fn create_texture_view(
        &self,
        texture: TextureId,
        d: &TextureViewDescriptor,
    ) -> Result<TextureViewId, ResourceError> {
        if self.refuse_views.load(Ordering::Relaxed) {
            return Err(Self::refusal());
        }
        let mut log = self.log.lock_recovered();
        let id = TextureViewId(log.next());
        log.views.push(CreatedView {
            view: id,
            texture,
            format: d.format,
            base_mip_level: d.base_mip_level,
            mip_level_count: d.mip_level_count,
        });
        Ok(id)
    }
    fn destroy_texture_view(&self, id: TextureViewId) -> Result<(), ResourceError> {
        let mut log = self.log.lock_recovered();
        log.destroyed_views.push(id);
        log.destroy(Destroyed::View(id));
        Ok(())
    }
    fn create_sampler(&self, _d: &SamplerDescriptor) -> Result<SamplerId, ResourceError> {
        if self.refuse_samplers.load(Ordering::Relaxed) {
            return Err(ResourceError::BackendError("no room for a sampler".into()));
        }
        let mut log = self.log.lock_recovered();
        let id = SamplerId(log.next());
        log.samplers.push(id);
        Ok(id)
    }
    fn destroy_sampler(&self, _id: SamplerId) -> Result<(), ResourceError> {
        Ok(())
    }
    fn create_command_encoder(&self, _label: Option<&str>) -> Box<dyn CommandEncoder> {
        Box::new(RecordingEncoder::new(Arc::clone(&self.log)))
    }
    fn submit_command_buffer(&self, command_buffer: CommandBufferId) {
        let mut log = self.log.lock_recovered();
        log.submitted.push(command_buffer);
        log.calls.push(Call::Submit(command_buffer));
    }
    fn get_surface_format(&self) -> Option<TextureFormat> {
        None
    }
    fn get_surface_size(&self) -> (u32, u32) {
        (0, 0)
    }
    fn get_adapter_info(&self) -> GraphicsAdapterInfo {
        unreachable!("the material projection reads no adapter")
    }
    fn supports_feature(&self, _feature_name: &str) -> bool {
        false
    }
    fn caps(&self) -> DeviceCaps {
        DeviceCaps {
            view_formats: !self.no_view_formats,
            ..DeviceCaps::default()
        }
    }
}

/// A pipeline system whose every material layout is [`MATERIAL_LAYOUT`],
/// every inline layout [`INLINE_LAYOUT`] and every render pipeline
/// [`ANY_PIPELINE`].
#[derive(Debug, Default)]
pub(crate) struct LayoutOnlyPipelines;

impl PipelineSystem for LayoutOnlyPipelines {
    fn layout(
        &self,
        _device: &dyn GraphicsDevice,
        _key: LayoutKey,
        _variant: &ShaderVariantKey,
    ) -> Result<BindGroupLayoutId, RenderError> {
        Ok(MATERIAL_LAYOUT)
    }
    fn inline_layout(
        &self,
        _device: &dyn GraphicsDevice,
        _label: &'static str,
        _entries: &[BindGroupLayoutEntry],
    ) -> Result<BindGroupLayoutId, RenderError> {
        Ok(INLINE_LAYOUT)
    }
    fn pipeline(
        &self,
        _device: &dyn GraphicsDevice,
        _spec: &PipelineSpec,
    ) -> Result<RenderPipelineId, RenderError> {
        Ok(ANY_PIPELINE)
    }
    fn compute_pipeline(
        &self,
        _device: &dyn GraphicsDevice,
        _spec: &ComputePipelineSpec,
    ) -> Result<ComputePipelineId, RenderError> {
        unreachable!("the material projection builds no pipeline")
    }
}
