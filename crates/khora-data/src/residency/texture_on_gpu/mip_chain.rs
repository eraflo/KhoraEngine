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

//! A texture's mip chain, drawn on the GPU from its level 0.

use std::borrow::Cow;

use khora_core::math::{Extent3D, LinearRgba};
use khora_core::renderer::api::command::{
    BindGroupDescriptor, BindGroupEntry, BindGroupId, BindGroupLayoutEntry, BindGroupLayoutId,
    BindingResource, BindingType, LoadOp, Operations, RenderPassColorAttachment,
    RenderPassDescriptor, StoreOp, TextureSampleType, TextureViewDimension,
};
use khora_core::renderer::api::pipeline::state::ColorWrites;
use khora_core::renderer::api::pipeline::{
    ColorTargetStateDescriptor, LayoutSpec, MultisampleStateDescriptor, PipelineSpec,
    PrimitiveStateDescriptor,
};
use khora_core::renderer::api::resource::{
    ImageAspect, SampleCount, TextureFormat, TextureId, TextureViewDescriptor, TextureViewId,
};
use khora_core::renderer::api::shader::ShaderVariantKey;
use khora_core::renderer::api::util::ShaderStageFlags;
use khora_core::renderer::traits::PipelineSystem;
use khora_core::renderer::GraphicsDevice;

use super::{refused, TextureForm};
use khora_core::residency::ResidencyError;

/// The downsample shader, drawing one level from the level above it.
const MIP_DOWNSAMPLE: &str = "khora::pipelines::mip_downsample";

/// The label of the downsample's one layout: the source level, group 0.
const MIP_DOWNSAMPLE_LAYOUT: &str = "mip_downsample";

/// Returns how many levels the chain of a texture of `size` has: down to one pixel.
pub(super) fn mip_levels(size: Extent3D) -> u32 {
    32 - size.width.max(size.height).max(1).leading_zeros()
}

/// Draws levels 1.. of `texture` from its level 0, in `form`'s way, and submits them.
///
/// One render pass per level, each reading the level above it alone, in one
/// encoder submitted once. All or nothing: a refusal destroys what the chain
/// made and submits nothing; the caller gives the texture back. Once
/// submitted, the per-level views and bind groups are destroyed: the device
/// keeps what a submission uses alive until it ran.
pub(super) fn draw_mip_chain(
    device: &dyn GraphicsDevice,
    pipelines: &dyn PipelineSystem,
    texture: TextureId,
    format: TextureFormat,
    form: TextureForm,
    levels: u32,
) -> Result<(), ResidencyError> {
    if levels <= 1 {
        return Ok(());
    }
    let mut made = Made::default();
    let drawn = record(device, pipelines, texture, format, form, levels, &mut made);
    made.destroy(device);
    drawn
}

/// The per-level views and bind groups a chain made, destroyed once it is submitted or refused.
#[derive(Default)]
struct Made {
    views: Vec<TextureViewId>,
    bind_groups: Vec<BindGroupId>,
}

impl Made {
    /// Gives back every view and bind group made.
    fn destroy(self, device: &dyn GraphicsDevice) {
        for bind_group in self.bind_groups {
            if let Err(error) = device.destroy_bind_group(bind_group) {
                log::warn!("giving back a mip level's bind group: {error:?}");
            }
        }
        for view in self.views {
            if let Err(error) = device.destroy_texture_view(view) {
                log::warn!("giving back a mip level's view: {error:?}");
            }
        }
    }
}

/// Makes the chain's views and bind groups into `made`, records its passes and submits them.
fn record(
    device: &dyn GraphicsDevice,
    pipelines: &dyn PipelineSystem,
    texture: TextureId,
    format: TextureFormat,
    form: TextureForm,
    levels: u32,
    made: &mut Made,
) -> Result<(), ResidencyError> {
    let layout = pipelines
        .inline_layout(device, MIP_DOWNSAMPLE_LAYOUT, &[source_entry()])
        .map_err(|error| refused("its mip layout", &error))?;
    let pipeline = pipelines
        .pipeline(device, &downsample_spec(form, format))
        .map_err(|error| refused("its mip pipeline", &error))?;

    for level in 1..levels {
        let view = level_view(device, texture, level - 1)?;
        made.views.push(view);
        made.bind_groups
            .push(source_bind_group(device, layout, view)?);
    }

    let mut encoder = device.create_command_encoder(Some("mip chain"));
    for level in 1..levels {
        let index = (level - 1) as usize;
        let attachments = [RenderPassColorAttachment {
            view: &made.views[index],
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Clear(LinearRgba::BLACK),
                store: StoreOp::Store,
            },
            base_array_layer: 0,
            base_mip_level: level,
        }];
        let mut pass = encoder
            .begin_render_pass(&RenderPassDescriptor {
                label: Some("mip level"),
                color_attachments: &attachments,
                depth_stencil_attachment: None,
            })
            .map_err(|error| refused("a mip level's pass", &error))?;
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &made.bind_groups[index], &[]);
        pass.draw(0..3, 0..1);
    }
    match encoder.finish() {
        Some(commands) => {
            device.submit_command_buffer(commands);
            Ok(())
        }
        None => Err(refused("its mip chain's commands", &"no command buffer")),
    }
}

/// Returns the source level's binding: one unfiltered 2D float texture, read by the fragment stage.
fn source_entry() -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding: 0,
        visibility: ShaderStageFlags::FRAGMENT,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: false },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
    }
}

/// Returns the downsample pipeline drawing `form`'s levels into `format`.
fn downsample_spec(form: TextureForm, format: TextureFormat) -> PipelineSpec {
    PipelineSpec {
        label: "mip downsample",
        shader: MIP_DOWNSAMPLE,
        variant: ShaderVariantKey::empty(),
        bind_group_layouts: vec![LayoutSpec::Inline {
            label: MIP_DOWNSAMPLE_LAYOUT,
            entries: Cow::Owned(vec![source_entry()]),
        }],
        vertex_buffers: Vec::new(),
        vs_entry: "vs_main",
        fs_entry: Some(match form {
            TextureForm::Normal => "fs_mip_normal",
            TextureForm::Linear | TextureForm::Srgb => "fs_mip",
        }),
        primitive: PrimitiveStateDescriptor::default(),
        depth_stencil: None,
        color_targets: vec![ColorTargetStateDescriptor {
            format,
            blend: None,
            write_mask: ColorWrites::ALL,
        }],
        multisample: MultisampleStateDescriptor {
            count: SampleCount::X1,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
    }
}

/// Makes a view of `texture`'s level `level` alone.
fn level_view(
    device: &dyn GraphicsDevice,
    texture: TextureId,
    level: u32,
) -> Result<TextureViewId, ResidencyError> {
    device
        .create_texture_view(
            texture,
            &TextureViewDescriptor {
                label: Some(Cow::Borrowed("mip level view")),
                format: None,
                dimension: None,
                aspect: ImageAspect::All,
                base_mip_level: level,
                mip_level_count: Some(1),
                base_array_layer: 0,
                array_layer_count: None,
            },
        )
        .map_err(|error| refused("a mip level's view", &error))
}

/// Makes the bind group reading `view` as the downsample's source.
fn source_bind_group(
    device: &dyn GraphicsDevice,
    layout: BindGroupLayoutId,
    view: TextureViewId,
) -> Result<BindGroupId, ResidencyError> {
    device
        .create_bind_group(&BindGroupDescriptor {
            label: Some("mip level source"),
            layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(view),
                _phantom: std::marker::PhantomData,
            }],
        })
        .map_err(|error| refused("a mip level's bind group", &error))
}

#[cfg(test)]
mod tests {
    use khora_core::math::Extent3D;

    use super::mip_levels;

    #[test]
    fn mip_levels_counts_down_to_one_pixel_on_the_longest_side() {
        let size = |width, height| Extent3D {
            width,
            height,
            depth_or_array_layers: 1,
        };
        assert_eq!(mip_levels(size(1, 1)), 1);
        assert_eq!(mip_levels(size(2, 1)), 2);
        assert_eq!(mip_levels(size(256, 256)), 9);
        assert_eq!(mip_levels(size(300, 20)), 9);
        assert_eq!(mip_levels(size(0, 0)), 1);
    }
}
