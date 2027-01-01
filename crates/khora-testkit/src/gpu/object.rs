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

//! What a fake GPU makes.

use khora_core::math::Extent3D;
use khora_core::renderer::api::command::{
    BindGroupDescriptor, BindGroupLayoutEntry, BindGroupLayoutId, BindingResource,
};
use khora_core::renderer::api::pipeline::PipelineLayoutId;
use khora_core::renderer::api::resource::{
    BufferId, BufferUsage, SamplerId, TextureFormat, TextureId, TextureUsage, TextureViewDimension,
    TextureViewId,
};
use khora_core::renderer::api::shader::ShaderModuleId;

/// The kinds a lane owns once it made them, and gives back when it shuts down.
///
/// Layouts, shader modules and pipelines belong to the pipeline system.
pub const LANE_OWNED: [GpuKind; 5] = [
    GpuKind::Buffer,
    GpuKind::Texture,
    GpuKind::TextureView,
    GpuKind::Sampler,
    GpuKind::BindGroup,
];

/// A kind of object a device makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GpuKind {
    /// A buffer.
    Buffer,
    /// A texture.
    Texture,
    /// A view of a texture.
    TextureView,
    /// A sampler.
    Sampler,
    /// A bind group.
    BindGroup,
    /// The layout of a bind group.
    BindGroupLayout,
    /// A shader module.
    ShaderModule,
    /// The layout of a pipeline.
    PipelineLayout,
    /// A render pipeline.
    RenderPipeline,
    /// A compute pipeline.
    ComputePipeline,
}

/// An object, as it was asked for.
#[derive(Debug, Clone)]
pub enum GpuObject {
    /// A buffer.
    Buffer {
        /// Its size in bytes.
        size: u64,
        /// What it may be used as.
        usage: BufferUsage,
    },
    /// A texture.
    Texture {
        /// Its size in texels, and its layers.
        size: Extent3D,
        /// The format of its texels.
        format: TextureFormat,
        /// What it may be used as.
        usage: TextureUsage,
        /// How many mip levels it holds.
        mip_level_count: u32,
        /// The formats its views may take besides its own.
        view_formats: Vec<TextureFormat>,
    },
    /// A view of a texture.
    TextureView {
        /// The texture it is of.
        texture: TextureId,
        /// The format it asks, when it is not the texture's.
        format: Option<TextureFormat>,
        /// What it is read as; `None`, what the texture is.
        dimension: Option<TextureViewDimension>,
        /// The first mip level it covers.
        base_mip_level: u32,
        /// How many levels it covers; `None`, every level from its first.
        mip_level_count: Option<u32>,
        /// The first layer it covers.
        base_array_layer: u32,
    },
    /// A sampler.
    Sampler,
    /// A bind group.
    BindGroup {
        /// The layout it is on.
        layout: BindGroupLayoutId,
        /// What it binds, by binding.
        entries: Vec<(u32, BoundResource)>,
    },
    /// The layout of a bind group.
    BindGroupLayout {
        /// What it holds.
        entries: Vec<BindGroupLayoutEntry>,
    },
    /// A shader module.
    ShaderModule {
        /// Its WGSL.
        source: String,
    },
    /// The layout of a pipeline.
    PipelineLayout {
        /// The layout of each of its bind groups.
        groups: Vec<BindGroupLayoutId>,
    },
    /// A render pipeline.
    RenderPipeline {
        /// The module and the entry point of its vertex stage.
        vertex: (ShaderModuleId, String),
        /// The module and the entry point of its fragment stage.
        fragment: Option<(ShaderModuleId, String)>,
        /// Its layout.
        layout: Option<PipelineLayoutId>,
    },
    /// A compute pipeline.
    ComputePipeline {
        /// Its module and its entry point.
        compute: (ShaderModuleId, String),
        /// Its layout.
        layout: Option<PipelineLayoutId>,
    },
}

impl GpuObject {
    /// Returns the kind of the object.
    pub fn kind(&self) -> GpuKind {
        match self {
            Self::Buffer { .. } => GpuKind::Buffer,
            Self::Texture { .. } => GpuKind::Texture,
            Self::TextureView { .. } => GpuKind::TextureView,
            Self::Sampler => GpuKind::Sampler,
            Self::BindGroup { .. } => GpuKind::BindGroup,
            Self::BindGroupLayout { .. } => GpuKind::BindGroupLayout,
            Self::ShaderModule { .. } => GpuKind::ShaderModule,
            Self::PipelineLayout { .. } => GpuKind::PipelineLayout,
            Self::RenderPipeline { .. } => GpuKind::RenderPipeline,
            Self::ComputePipeline { .. } => GpuKind::ComputePipeline,
        }
    }

    /// Returns the bind group `descriptor` asks for.
    pub(super) fn bind_group(descriptor: &BindGroupDescriptor) -> Self {
        let bound = |resource: &BindingResource| match resource {
            BindingResource::Buffer(binding) => BoundResource::Buffer(binding.buffer),
            BindingResource::TextureView(view) => BoundResource::View(*view),
            BindingResource::Sampler(sampler) => BoundResource::Sampler(*sampler),
        };
        Self::BindGroup {
            layout: descriptor.layout,
            entries: (descriptor.entries.iter())
                .map(|entry| (entry.binding, bound(&entry.resource)))
                .collect(),
        }
    }

    /// Returns what a view or a bind group is made over, none for any other object.
    pub(super) fn uses(&self) -> Vec<(GpuKind, usize)> {
        match self {
            Self::TextureView { texture, .. } => vec![(GpuKind::Texture, texture.0)],
            Self::BindGroup { layout, entries } => {
                let bound = entries.iter().map(|(_, bound)| match bound {
                    BoundResource::Buffer(id) => (GpuKind::Buffer, id.0),
                    BoundResource::View(id) => (GpuKind::TextureView, id.0),
                    BoundResource::Sampler(id) => (GpuKind::Sampler, id.0),
                });
                bound
                    .chain([(GpuKind::BindGroupLayout, layout.0)])
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// Returns the shader modules a pipeline is built from, none for any other object.
    pub(super) fn modules(&self) -> Vec<ShaderModuleId> {
        match self {
            Self::RenderPipeline {
                vertex, fragment, ..
            } => [Some(vertex), fragment.as_ref()]
                .into_iter()
                .flatten()
                .map(|(module, _)| *module)
                .collect(),
            Self::ComputePipeline { compute, .. } => vec![compute.0],
            _ => Vec::new(),
        }
    }
}

/// What one binding of a bind group binds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundResource {
    /// A buffer.
    Buffer(BufferId),
    /// A texture view.
    View(TextureViewId),
    /// A sampler.
    Sampler(SamplerId),
}
