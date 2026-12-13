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

//! `TextureOnGpu`: a decoded texture uploaded to the GPU with its mip chain,
//! once per form a material reads it in, kept under its uuid and form in the
//! asset store's `Assets<GpuTexture>`.

mod gpu_texture;
mod mip_chain;
mod texture_form;
mod texture_reach;

use std::borrow::Cow;
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::math::Origin3D;
use khora_core::renderer::api::resource::{
    CpuTexture, ImageAspect, SampleCount, TextureColorSpace, TextureDescriptor, TextureDimension,
    TextureFormat, TextureId, TextureUsage, TextureViewDescriptor, TextureViewId,
};
use khora_core::renderer::traits::PipelineSystem;
use khora_core::renderer::GraphicsDevice;
use khora_core::residency::{DeviceClass, Residency, ResidencyError};
use khora_core::Runtime;

pub use gpu_texture::GpuTexture;
pub use texture_form::TextureForm;
pub use texture_reach::TextureReach;

use super::{Copies, MadeOffFrame};
use crate::gpu::{Gpu, GpuReach};

/// A texture, as one GPU upload with its mip chain per form a material reads it in.
///
/// A view shares its texture's mips, and one chain cannot be right for colour
/// (filtered in linear light) and for data (filtered on the raw values): so
/// each form is a copy of its own, and none is derived.
pub struct TextureOnGpu;

impl Residency for TextureOnGpu {
    const NAME: &'static str = "gpu_texture_sync";
    const DEVICE: DeviceClass = DeviceClass::Gpu;
    type Source = CpuTexture;
    type Resident = GpuTexture;
    type Form = TextureForm;
    type Target<'a> = TextureReach<'a>;

    fn target(runtime: &Runtime) -> Option<TextureReach<'_>> {
        Some(TextureReach {
            device: &**runtime.look_up::<Arc<dyn GraphicsDevice>>()?,
            pipelines: &**runtime.look_up::<Arc<dyn PipelineSystem>>()?,
        })
    }

    /// Uploads `texture` in `form`'s format, draws its mip chain and makes its view.
    ///
    /// Linear and Normal upload the texture's linear format, Srgb its sRGB
    /// twin: read and written through sRGB, its levels are filtered in linear
    /// light. Normal renormalises each level.
    fn make(
        _uuid: AssetUUID,
        texture: &CpuTexture,
        form: TextureForm,
        reach: &mut TextureReach<'_>,
    ) -> Result<GpuTexture, ResidencyError> {
        let format = match form {
            TextureForm::Linear | TextureForm::Normal => {
                texture.format.with_color_space(TextureColorSpace::Linear)
            }
            TextureForm::Srgb => texture.format.with_color_space(TextureColorSpace::Srgb),
        };
        upload(*reach, texture, format, form)
    }

    /// Gives back the view and the texture.
    fn release(texture: &GpuTexture, reach: &mut TextureReach<'_>) {
        let device = reach.device;
        if let Err(error) = device.destroy_texture_view(texture.view) {
            log::warn!("giving back a texture view: {error:?}");
        }
        if let Err(error) = device.destroy_texture(texture.texture) {
            log::warn!("giving back a texture: {error:?}");
        }
    }
}

impl MadeOffFrame for TextureOnGpu {
    type Device = Gpu;

    fn copy_target<'a>(reach: &GpuReach<'a>, _copies: Copies<'a>) -> TextureReach<'a> {
        TextureReach {
            device: reach.device,
            pipelines: reach.pipelines,
        }
    }
}

crate::register_residency!(TextureOnGpu, wanted = Dependency, off_frame = Gpu);

/// Returns the refusal of a texture whose `what` the device refused.
fn refused(what: &str, error: &dyn std::fmt::Debug) -> ResidencyError {
    ResidencyError::refused(
        TextureOnGpu::NAME,
        format!("the device refused {what}: {error:?}"),
    )
}

/// Uploads `texture` in `format`, draws its mip chain in `form`'s way and makes its view.
///
/// All or nothing: a texture whose pixels, chain or view the device refuses is given back.
fn upload(
    reach: TextureReach<'_>,
    texture: &CpuTexture,
    format: TextureFormat,
    form: TextureForm,
) -> Result<GpuTexture, ResidencyError> {
    let device = reach.device;
    let levels = mip_chain::mip_levels(texture.size);
    let id = device
        .create_texture(&TextureDescriptor {
            label: Some(Cow::Borrowed("texture")),
            size: texture.size,
            mip_level_count: levels,
            sample_count: SampleCount::X1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsage::TEXTURE_BINDING
                | TextureUsage::COPY_DST
                | TextureUsage::RENDER_ATTACHMENT,
            view_formats: Cow::Borrowed(&[]),
        })
        .map_err(|error| refused("its texture", &error))?;
    let made = device
        .write_texture(
            id,
            &texture.pixels,
            Some(format.bytes_per_pixel() * texture.size.width),
            Origin3D::default(),
            texture.size,
        )
        .map_err(|error| refused("its pixels", &error))
        .and_then(|()| mip_chain::draw_mip_chain(device, reach.pipelines, id, format, form, levels))
        .and_then(|()| view(device, id));
    match made {
        Ok(view) => Ok(GpuTexture {
            texture: id,
            view,
            format,
        }),
        Err(refusal) => {
            if let Err(error) = device.destroy_texture(id) {
                log::warn!("giving back a texture whose upload failed: {error:?}");
            }
            Err(refusal)
        }
    }
}

/// Makes the view of every level of `texture`, in its own format.
fn view(device: &dyn GraphicsDevice, texture: TextureId) -> Result<TextureViewId, ResidencyError> {
    device
        .create_texture_view(
            texture,
            &TextureViewDescriptor {
                label: Some(Cow::Borrowed("texture_view")),
                format: None,
                dimension: None,
                aspect: ImageAspect::All,
                base_mip_level: 0,
                mip_level_count: None,
                base_array_layer: 0,
                array_layer_count: None,
            },
        )
        .map_err(|error| refused("its view", &error))
}

#[cfg(test)]
mod tests;
