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

//! [`UploadLog`]: a device that makes whatever it is asked to, keeps the
//! texels it was given, and records every upload, copy and destruction.

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use khora_core::math::dimension::{Extent3D, Origin3D};
use khora_core::renderer::api::command::{
    BindGroupDescriptor, BindGroupId, BindGroupLayoutDescriptor, BindGroupLayoutId,
    CommandBufferId, ComputePassDescriptor, RenderPassDescriptor,
};
use khora_core::renderer::api::device::GraphicsAdapterInfo;
use khora_core::renderer::api::pipeline::{
    ComputePipelineDescriptor, ComputePipelineId, PipelineLayoutDescriptor, PipelineLayoutId,
    RenderPipelineDescriptor, RenderPipelineId,
};
use khora_core::renderer::api::resource::{
    BufferDescriptor, BufferId, SamplerDescriptor, SamplerId, TextureDescriptor, TextureFormat,
    TextureId, TextureUsage, TextureViewDescriptor, TextureViewId,
};
use khora_core::renderer::api::shader::{ShaderModuleDescriptor, ShaderModuleId};
use khora_core::renderer::error::ResourceError;
use khora_core::renderer::traits::{
    CommandEncoder, ComputePass, GpuProfiler, GraphicsDevice, RenderPass, RenderPassError,
};

/// The bytes of one texel of every texture the tests make.
const TEXEL: u32 = 4;

/// One texture upload: the texture, its size and its bytes.
#[derive(Debug, Clone)]
pub(super) struct Upload {
    pub(super) texture: TextureId,
    pub(super) size: Extent3D,
    pub(super) bytes: Vec<u8>,
}

/// One copy of a region from a texture to another, as submitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TextureCopy {
    pub(super) source: TextureId,
    pub(super) source_origin: Origin3D,
    pub(super) destination: TextureId,
    pub(super) destination_origin: Origin3D,
    pub(super) size: Extent3D,
}

/// A texture made: its id, its usage, its width and the texels it holds now.
#[derive(Debug)]
struct Texels {
    id: TextureId,
    usage: TextureUsage,
    width: u32,
    bytes: Vec<u8>,
}

impl Texels {
    /// Returns the byte offset of the texel at `(x, y)`.
    fn at(&self, x: u32, y: u32) -> usize {
        ((y * self.width + x) * TEXEL) as usize
    }

    /// Returns the rows of the `size` region at `origin`, one after the other.
    fn read(&self, origin: Origin3D, size: Extent3D) -> Vec<u8> {
        let row = (size.width * TEXEL) as usize;
        (0..size.height)
            .flat_map(|y| {
                let start = self.at(origin.x, origin.y + y);
                self.bytes[start..start + row].to_vec()
            })
            .collect()
    }

    /// Writes `bytes`, the rows of the `size` region at `origin`, one after the other.
    ///
    /// Bytes too few for the region write nothing.
    fn write(&mut self, origin: Origin3D, size: Extent3D, bytes: &[u8]) {
        let row = (size.width * TEXEL) as usize;
        if bytes.len() < row * size.height as usize {
            return;
        }
        for y in 0..size.height {
            let start = self.at(origin.x, origin.y + y);
            let from = y as usize * row;
            self.bytes[start..start + row].copy_from_slice(&bytes[from..from + row]);
        }
    }
}

/// A device that creates whatever it is asked to and records every texture
/// made, upload, copy and texture or view destroyed.
///
/// It keeps the texels of each texture: an upload writes them, a submitted
/// copy moves them, so a test reads what a rect of the atlas holds now.
#[derive(Debug, Default)]
pub(super) struct UploadLog {
    next_id: AtomicUsize,
    uploads: Mutex<Vec<Upload>>,
    textures: Mutex<Vec<Texels>>,
    views: Mutex<Vec<(TextureViewId, TextureId)>>,
    destroyed_textures: Mutex<Vec<TextureId>>,
    destroyed_views: Mutex<Vec<TextureViewId>>,
    /// The copies each finished command buffer holds, until it is submitted.
    finished: Arc<Mutex<HashMap<CommandBufferId, Vec<TextureCopy>>>>,
    copies: Mutex<Vec<TextureCopy>>,
}

impl UploadLog {
    fn id(&self) -> usize {
        self.next_id.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// The uploads of a `width`×`height` image, in order.
    pub(super) fn uploads_of(&self, width: u32, height: u32) -> Vec<Upload> {
        self.uploads
            .lock()
            .expect("the upload log")
            .iter()
            .filter(|upload| upload.size.width == width && upload.size.height == height)
            .cloned()
            .collect()
    }

    /// The last upload of a `width`×`height` image.
    pub(super) fn last_upload_of(&self, width: u32, height: u32) -> Upload {
        self.uploads_of(width, height)
            .pop()
            .unwrap_or_else(|| panic!("no {width}×{height} image was uploaded"))
    }

    /// Every texture made, in order.
    pub(super) fn textures(&self) -> Vec<TextureId> {
        self.textures
            .lock()
            .expect("the texture log")
            .iter()
            .map(|texture| texture.id)
            .collect()
    }

    /// The usage `texture` was made with.
    pub(super) fn usage_of(&self, texture: TextureId) -> TextureUsage {
        self.textures
            .lock()
            .expect("the texture log")
            .iter()
            .find(|made| made.id == texture)
            .map(|made| made.usage)
            .unwrap_or_else(|| panic!("{texture:?} was never made"))
    }

    /// The first view made of `texture`.
    pub(super) fn view_of(&self, texture: TextureId) -> TextureViewId {
        self.views
            .lock()
            .expect("the view log")
            .iter()
            .find(|(_, of)| *of == texture)
            .map(|(view, _)| *view)
            .unwrap_or_else(|| panic!("no view of {texture:?} was made"))
    }

    /// The texels `texture` holds now in the `size` region at `origin`, row after row.
    pub(super) fn texels(&self, texture: TextureId, origin: Origin3D, size: Extent3D) -> Vec<u8> {
        self.textures
            .lock()
            .expect("the texture log")
            .iter()
            .find(|made| made.id == texture)
            .map(|made| made.read(origin, size))
            .unwrap_or_else(|| panic!("{texture:?} was never made"))
    }

    /// Every texture destroyed, in order.
    pub(super) fn destroyed_textures(&self) -> Vec<TextureId> {
        self.destroyed_textures
            .lock()
            .expect("the texture log")
            .clone()
    }

    /// Every view destroyed, in order.
    pub(super) fn destroyed_views(&self) -> Vec<TextureViewId> {
        self.destroyed_views.lock().expect("the view log").clone()
    }

    /// Every copy between two textures submitted, in order.
    pub(super) fn copies(&self) -> Vec<TextureCopy> {
        self.copies.lock().expect("the copy log").clone()
    }
}

impl GraphicsDevice for UploadLog {
    fn create_shader_module(
        &self,
        _d: &ShaderModuleDescriptor,
    ) -> Result<ShaderModuleId, ResourceError> {
        Ok(ShaderModuleId(self.id()))
    }
    fn destroy_shader_module(&self, _id: ShaderModuleId) -> Result<(), ResourceError> {
        Ok(())
    }
    fn create_render_pipeline(
        &self,
        _d: &RenderPipelineDescriptor,
    ) -> Result<RenderPipelineId, ResourceError> {
        Ok(RenderPipelineId(self.id()))
    }
    fn replace_render_pipeline(
        &self,
        _id: RenderPipelineId,
        _d: &RenderPipelineDescriptor,
    ) -> Result<(), ResourceError> {
        Ok(())
    }
    fn create_pipeline_layout(
        &self,
        _d: &PipelineLayoutDescriptor,
    ) -> Result<PipelineLayoutId, ResourceError> {
        Ok(PipelineLayoutId(self.id()))
    }
    fn destroy_render_pipeline(&self, _id: RenderPipelineId) -> Result<(), ResourceError> {
        Ok(())
    }
    fn create_compute_pipeline(
        &self,
        _d: &ComputePipelineDescriptor,
    ) -> Result<ComputePipelineId, ResourceError> {
        Ok(ComputePipelineId(self.id() as u64))
    }
    fn replace_compute_pipeline(
        &self,
        _id: ComputePipelineId,
        _d: &ComputePipelineDescriptor,
    ) -> Result<(), ResourceError> {
        Ok(())
    }
    fn destroy_compute_pipeline(&self, _id: ComputePipelineId) -> Result<(), ResourceError> {
        Ok(())
    }
    fn create_bind_group_layout(
        &self,
        _d: &BindGroupLayoutDescriptor,
    ) -> Result<BindGroupLayoutId, ResourceError> {
        Ok(BindGroupLayoutId(self.id()))
    }
    fn create_bind_group(&self, _d: &BindGroupDescriptor) -> Result<BindGroupId, ResourceError> {
        Ok(BindGroupId(self.id()))
    }
    fn destroy_bind_group_layout(&self, _id: BindGroupLayoutId) -> Result<(), ResourceError> {
        Ok(())
    }
    fn destroy_bind_group(&self, _id: BindGroupId) -> Result<(), ResourceError> {
        Ok(())
    }
    fn create_buffer(&self, _d: &BufferDescriptor) -> Result<BufferId, ResourceError> {
        Ok(BufferId(self.id()))
    }
    fn create_buffer_with_data(
        &self,
        _d: &BufferDescriptor,
        _data: &[u8],
    ) -> Result<BufferId, ResourceError> {
        Ok(BufferId(self.id()))
    }
    fn destroy_buffer(&self, _id: BufferId) -> Result<(), ResourceError> {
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
    ) -> Box<dyn Future<Output = Result<(), ResourceError>> + Send + 'static> {
        Box::new(async { Ok(()) })
    }
    fn create_texture(&self, d: &TextureDescriptor) -> Result<TextureId, ResourceError> {
        let texture = TextureId(self.id());
        self.textures.lock().expect("the texture log").push(Texels {
            id: texture,
            usage: d.usage,
            width: d.size.width,
            bytes: vec![0; (d.size.width * d.size.height * TEXEL) as usize],
        });
        Ok(texture)
    }
    fn destroy_texture(&self, id: TextureId) -> Result<(), ResourceError> {
        self.destroyed_textures
            .lock()
            .expect("the texture log")
            .push(id);
        Ok(())
    }
    fn write_texture(
        &self,
        texture_id: TextureId,
        data: &[u8],
        _bytes_per_row: Option<u32>,
        offset: Origin3D,
        size: Extent3D,
    ) -> Result<(), ResourceError> {
        if let Some(texels) = self
            .textures
            .lock()
            .expect("the texture log")
            .iter_mut()
            .find(|made| made.id == texture_id)
        {
            texels.write(offset, size, data);
        }
        self.uploads.lock().expect("the upload log").push(Upload {
            texture: texture_id,
            size,
            bytes: data.to_vec(),
        });
        Ok(())
    }
    fn create_texture_view(
        &self,
        texture_id: TextureId,
        _d: &TextureViewDescriptor,
    ) -> Result<TextureViewId, ResourceError> {
        let view = TextureViewId(self.id());
        self.views
            .lock()
            .expect("the view log")
            .push((view, texture_id));
        Ok(view)
    }
    fn destroy_texture_view(&self, id: TextureViewId) -> Result<(), ResourceError> {
        self.destroyed_views.lock().expect("the view log").push(id);
        Ok(())
    }
    fn create_sampler(&self, _d: &SamplerDescriptor) -> Result<SamplerId, ResourceError> {
        Ok(SamplerId(self.id()))
    }
    fn destroy_sampler(&self, _id: SamplerId) -> Result<(), ResourceError> {
        Ok(())
    }
    fn create_command_encoder(&self, _label: Option<&str>) -> Box<dyn CommandEncoder> {
        Box::new(CopyEncoder {
            buffer: CommandBufferId(self.id() as u64),
            copies: Vec::new(),
            finished: Arc::clone(&self.finished),
        })
    }
    fn submit_command_buffer(&self, command_buffer: CommandBufferId) {
        let copies = self
            .finished
            .lock()
            .expect("the finished buffers")
            .remove(&command_buffer)
            .unwrap_or_default();
        let mut textures = self.textures.lock().expect("the texture log");
        for copy in &copies {
            let region = textures
                .iter()
                .find(|made| made.id == copy.source)
                .map(|source| source.read(copy.source_origin, copy.size));
            let destination = textures.iter_mut().find(|made| made.id == copy.destination);
            if let (Some(region), Some(destination)) = (region, destination) {
                destination.write(copy.destination_origin, copy.size, &region);
            }
        }
        self.copies.lock().expect("the copy log").extend(copies);
    }
    fn get_surface_format(&self) -> Option<TextureFormat> {
        Some(TextureFormat::Rgba8UnormSrgb)
    }
    fn get_surface_size(&self) -> (u32, u32) {
        (800, 600)
    }
    fn get_adapter_info(&self) -> GraphicsAdapterInfo {
        GraphicsAdapterInfo::default()
    }
    fn supports_feature(&self, _feature_name: &str) -> bool {
        false
    }
}

/// An encoder of the [`UploadLog`]: it records copies between textures, run
/// on the device's texels once its buffer is submitted.
struct CopyEncoder {
    buffer: CommandBufferId,
    copies: Vec<TextureCopy>,
    finished: Arc<Mutex<HashMap<CommandBufferId, Vec<TextureCopy>>>>,
}

impl CommandEncoder for CopyEncoder {
    fn begin_render_pass<'e>(
        &'e mut self,
        _descriptor: &RenderPassDescriptor<'e>,
    ) -> Result<Box<dyn RenderPass<'e> + 'e>, RenderPassError> {
        unreachable!("the image residency draws nothing")
    }
    fn begin_compute_pass<'e>(
        &'e mut self,
        _descriptor: &ComputePassDescriptor<'e>,
    ) -> Box<dyn ComputePass<'e> + 'e> {
        unreachable!("the image residency dispatches nothing")
    }
    fn begin_profiler_compute_pass<'e>(
        &'e mut self,
        _label: Option<&str>,
        _profiler: &'e dyn GpuProfiler,
        _pass_index: u32,
    ) -> Box<dyn ComputePass<'e> + 'e> {
        unreachable!("the image residency profiles nothing")
    }
    fn copy_buffer_to_buffer(
        &mut self,
        _source: &BufferId,
        _source_offset: u64,
        _destination: &BufferId,
        _destination_offset: u64,
        _size: u64,
    ) {
        unreachable!("the image residency copies no buffer")
    }
    fn copy_texture_to_texture(
        &mut self,
        source: TextureId,
        source_origin: Origin3D,
        destination: TextureId,
        destination_origin: Origin3D,
        size: Extent3D,
    ) {
        self.copies.push(TextureCopy {
            source,
            source_origin,
            destination,
            destination_origin,
            size,
        });
    }
    fn finish(self: Box<Self>) -> Option<CommandBufferId> {
        self.finished
            .lock()
            .expect("the finished buffers")
            .insert(self.buffer, self.copies);
        Some(self.buffer)
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
