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

//! A fake GPU, as the engine sees it.

use std::future::Future;
use std::sync::atomic::Ordering;

use khora_core::gpu::DeviceCaps;
use khora_core::math::{Extent3D, Origin3D};
use khora_core::renderer::api::command::{
    BindGroupDescriptor, BindGroupId, BindGroupLayoutDescriptor, BindGroupLayoutId, CommandBufferId,
};
use khora_core::renderer::api::device::GraphicsAdapterInfo;
use khora_core::renderer::api::pipeline::{
    ComputePipelineDescriptor, ComputePipelineId, PipelineLayoutDescriptor, PipelineLayoutId,
    RenderPipelineDescriptor, RenderPipelineId,
};
use khora_core::renderer::api::resource::{
    BufferDescriptor, BufferId, SamplerDescriptor, SamplerId, TextureDescriptor, TextureFormat,
    TextureId, TextureViewDescriptor, TextureViewId,
};
use khora_core::renderer::api::shader::{ShaderModuleDescriptor, ShaderModuleId, ShaderSourceData};
use khora_core::renderer::error::ResourceError;
use khora_core::renderer::traits::{CommandEncoder, GraphicsDevice};

use super::ask::Ask;
use super::encoder::FakeEncoder;
use super::event::{Event, Made, Upload, Write};
use super::object::{GpuKind, GpuObject};
use super::FakeGpu;

impl FakeGpu {
    /// Makes `object`, unless it is refused, and returns its number.
    fn make(&self, label: Option<&str>, object: GpuObject) -> Result<usize, ResourceError> {
        let label = label.unwrap_or_default();
        let kind = object.kind();
        let asked = self
            .holds_modules(&object)
            .and_then(|()| {
                let mut used = object.uses().into_iter();
                used.try_for_each(|(kind, id)| self.shared.usable(kind, id))
            })
            .and_then(|()| self.shared.check(Ask::Make(label, &object)));
        if let Err(refusal) = asked {
            self.shared.note(Event::Refused(kind));
            return Err(refusal);
        }
        let id = self.shared.made.fetch_add(1, Ordering::SeqCst) + 1;
        self.shared.note(Event::Made(Made {
            id,
            label: label.to_owned(),
            object,
        }));
        Ok(id)
    }

    /// Rebuilds the pipeline `id` as `object`.
    fn replace(
        &self,
        id: usize,
        label: Option<&str>,
        object: GpuObject,
    ) -> Result<(), ResourceError> {
        self.hold(object.kind(), id)?;
        self.holds_modules(&object)?;
        self.shared.check(Ask::Replace(object.kind(), id))?;
        self.shared.note(Event::Replaced(Made {
            id,
            label: label.unwrap_or_default().to_owned(),
            object,
        }));
        Ok(())
    }

    /// Destroys the object `id` of `kind`.
    fn destroy(&self, kind: GpuKind, id: usize) -> Result<(), ResourceError> {
        let held = self.hold(kind, id);
        self.shared.note(Event::Destroyed(kind, id));
        held
    }

    /// Checks that it holds the object `id` of `kind`.
    fn hold(&self, kind: GpuKind, id: usize) -> Result<(), ResourceError> {
        let held = self.alive_of(kind).iter().any(|made| made.id == id);
        held.then_some(()).ok_or(ResourceError::NotFound)
    }

    /// Checks that it holds the modules the pipeline `object` is built from.
    fn holds_modules(&self, object: &GpuObject) -> Result<(), ResourceError> {
        let mut modules = object.modules().into_iter();
        modules.try_for_each(|module| self.hold(GpuKind::ShaderModule, module.0))
    }
}

impl GraphicsDevice for FakeGpu {
    fn create_shader_module(
        &self,
        descriptor: &ShaderModuleDescriptor,
    ) -> Result<ShaderModuleId, ResourceError> {
        let ShaderSourceData::Wgsl(source) = &descriptor.source;
        let source = source.clone().into_owned();
        self.make(descriptor.label, GpuObject::ShaderModule { source })
            .map(ShaderModuleId)
    }

    fn destroy_shader_module(&self, id: ShaderModuleId) -> Result<(), ResourceError> {
        self.destroy(GpuKind::ShaderModule, id.0)
    }

    fn create_render_pipeline(
        &self,
        descriptor: &RenderPipelineDescriptor,
    ) -> Result<RenderPipelineId, ResourceError> {
        self.make(descriptor.label.as_deref(), render_pipeline(descriptor))
            .map(RenderPipelineId)
    }

    fn replace_render_pipeline(
        &self,
        id: RenderPipelineId,
        descriptor: &RenderPipelineDescriptor,
    ) -> Result<(), ResourceError> {
        self.replace(
            id.0,
            descriptor.label.as_deref(),
            render_pipeline(descriptor),
        )
    }

    fn create_pipeline_layout(
        &self,
        descriptor: &PipelineLayoutDescriptor,
    ) -> Result<PipelineLayoutId, ResourceError> {
        let groups = descriptor.bind_group_layouts.to_vec();
        self.make(
            descriptor.label.as_deref(),
            GpuObject::PipelineLayout { groups },
        )
        .map(PipelineLayoutId)
    }

    fn destroy_render_pipeline(&self, id: RenderPipelineId) -> Result<(), ResourceError> {
        self.destroy(GpuKind::RenderPipeline, id.0)
    }

    fn create_compute_pipeline(
        &self,
        descriptor: &ComputePipelineDescriptor,
    ) -> Result<ComputePipelineId, ResourceError> {
        self.make(descriptor.label.as_deref(), compute_pipeline(descriptor))
            .map(|id| ComputePipelineId(id as u64))
    }

    fn replace_compute_pipeline(
        &self,
        id: ComputePipelineId,
        descriptor: &ComputePipelineDescriptor,
    ) -> Result<(), ResourceError> {
        self.replace(
            id.0 as usize,
            descriptor.label.as_deref(),
            compute_pipeline(descriptor),
        )
    }

    fn destroy_compute_pipeline(&self, id: ComputePipelineId) -> Result<(), ResourceError> {
        self.destroy(GpuKind::ComputePipeline, id.0 as usize)
    }

    fn create_bind_group_layout(
        &self,
        descriptor: &BindGroupLayoutDescriptor,
    ) -> Result<BindGroupLayoutId, ResourceError> {
        let entries = descriptor.entries.to_vec();
        self.make(descriptor.label, GpuObject::BindGroupLayout { entries })
            .map(BindGroupLayoutId)
    }

    fn create_bind_group(
        &self,
        descriptor: &BindGroupDescriptor,
    ) -> Result<BindGroupId, ResourceError> {
        self.make(descriptor.label, GpuObject::bind_group(descriptor))
            .map(BindGroupId)
    }

    fn destroy_bind_group_layout(&self, id: BindGroupLayoutId) -> Result<(), ResourceError> {
        self.destroy(GpuKind::BindGroupLayout, id.0)
    }

    fn destroy_bind_group(&self, id: BindGroupId) -> Result<(), ResourceError> {
        self.destroy(GpuKind::BindGroup, id.0)
    }

    fn create_buffer(&self, descriptor: &BufferDescriptor) -> Result<BufferId, ResourceError> {
        let object = GpuObject::Buffer {
            size: descriptor.size,
            usage: descriptor.usage,
        };
        self.make(descriptor.label.as_deref(), object).map(BufferId)
    }

    fn create_buffer_with_data(
        &self,
        descriptor: &BufferDescriptor,
        data: &[u8],
    ) -> Result<BufferId, ResourceError> {
        let buffer = self.create_buffer(descriptor)?;
        self.write_buffer(buffer, 0, data)?;
        Ok(buffer)
    }

    fn destroy_buffer(&self, id: BufferId) -> Result<(), ResourceError> {
        self.destroy(GpuKind::Buffer, id.0)
    }

    fn write_buffer(&self, id: BufferId, offset: u64, data: &[u8]) -> Result<(), ResourceError> {
        self.shared.usable(GpuKind::Buffer, id.0)?;
        let size = self.find(GpuKind::Buffer, id.0).map(|made| made.size());
        if size.is_some_and(|size| offset + data.len() as u64 > size) {
            return Err(ResourceError::OutOfBounds);
        }
        self.shared.check(Ask::WriteBuffer(id))?;
        self.shared.note(Event::Wrote(Write {
            buffer: id,
            offset,
            data: data.to_vec(),
        }));
        Ok(())
    }

    fn write_buffer_async<'a>(
        &'a self,
        id: BufferId,
        offset: u64,
        data: &'a [u8],
    ) -> Box<dyn Future<Output = Result<(), ResourceError>> + Send + 'static> {
        let written = self.write_buffer(id, offset, data);
        Box::new(std::future::ready(written))
    }

    fn create_texture(&self, descriptor: &TextureDescriptor) -> Result<TextureId, ResourceError> {
        if !self.caps.view_formats && !descriptor.view_formats.is_empty() {
            self.shared.note(Event::Refused(GpuKind::Texture));
            return Err(ResourceError::BackendError(
                "this device has no view formats".into(),
            ));
        }
        let object = GpuObject::Texture {
            size: descriptor.size,
            format: descriptor.format,
            usage: descriptor.usage,
            mip_level_count: descriptor.mip_level_count,
            view_formats: descriptor.view_formats.to_vec(),
        };
        self.make(descriptor.label.as_deref(), object)
            .map(TextureId)
    }

    fn destroy_texture(&self, id: TextureId) -> Result<(), ResourceError> {
        self.destroy(GpuKind::Texture, id.0)
    }

    fn write_texture(
        &self,
        texture_id: TextureId,
        data: &[u8],
        bytes_per_row: Option<u32>,
        offset: Origin3D,
        size: Extent3D,
    ) -> Result<(), ResourceError> {
        self.shared.usable(GpuKind::Texture, texture_id.0)?;
        self.shared.check(Ask::WriteTexture(texture_id))?;
        self.shared.note(Event::Uploaded(Upload {
            texture: texture_id,
            origin: offset,
            size,
            bytes_per_row,
            data: data.to_vec(),
        }));
        Ok(())
    }

    fn create_texture_view(
        &self,
        texture_id: TextureId,
        descriptor: &TextureViewDescriptor,
    ) -> Result<TextureViewId, ResourceError> {
        let object = GpuObject::TextureView {
            texture: texture_id,
            format: descriptor.format,
            dimension: descriptor.dimension,
            base_mip_level: descriptor.base_mip_level,
            mip_level_count: descriptor.mip_level_count,
            base_array_layer: descriptor.base_array_layer,
        };
        self.make(descriptor.label.as_deref(), object)
            .map(TextureViewId)
    }

    fn destroy_texture_view(&self, id: TextureViewId) -> Result<(), ResourceError> {
        self.destroy(GpuKind::TextureView, id.0)
    }

    fn create_sampler(&self, descriptor: &SamplerDescriptor) -> Result<SamplerId, ResourceError> {
        self.make(descriptor.label.as_deref(), GpuObject::Sampler)
            .map(SamplerId)
    }

    fn destroy_sampler(&self, id: SamplerId) -> Result<(), ResourceError> {
        self.destroy(GpuKind::Sampler, id.0)
    }

    fn create_command_encoder(&self, _label: Option<&str>) -> Box<dyn CommandEncoder> {
        Box::new(FakeEncoder::open(&self.shared))
    }

    fn submit_command_buffer(&self, command_buffer: CommandBufferId) {
        self.shared.note(Event::Submitted(command_buffer));
    }

    fn get_surface_format(&self) -> Option<TextureFormat> {
        self.surface_format
    }

    fn get_surface_size(&self) -> (u32, u32) {
        self.surface_size
    }

    fn get_adapter_info(&self) -> GraphicsAdapterInfo {
        GraphicsAdapterInfo::default()
    }

    fn supports_feature(&self, _feature_name: &str) -> bool {
        true
    }

    fn caps(&self) -> DeviceCaps {
        self.caps
    }
}

/// Returns the render pipeline `descriptor` asks for.
fn render_pipeline(descriptor: &RenderPipelineDescriptor) -> GpuObject {
    let entry = descriptor.fragment_entry_point.as_deref();
    GpuObject::RenderPipeline {
        vertex: (
            descriptor.vertex_shader_module,
            descriptor.vertex_entry_point.clone().into_owned(),
        ),
        fragment: (descriptor.fragment_shader_module)
            .map(|module| (module, entry.unwrap_or_default().to_owned())),
        layout: descriptor.layout,
    }
}

/// Returns the compute pipeline `descriptor` asks for.
fn compute_pipeline(descriptor: &ComputePipelineDescriptor) -> GpuObject {
    GpuObject::ComputePipeline {
        compute: (
            descriptor.shader_module,
            descriptor.entry_point.clone().into_owned(),
        ),
        layout: descriptor.layout,
    }
}
