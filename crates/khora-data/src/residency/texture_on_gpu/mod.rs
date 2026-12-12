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

//! `TextureOnGpu`: a decoded texture uploaded once to the GPU, kept under its
//! uuid in the asset store's `Assets<GpuTexture>` for the materials that bind
//! it, each in the form it reads it in.

mod gpu_texture;
mod texture_form;

use std::borrow::Cow;
use std::sync::Arc;

use khora_core::math::Origin3D;
use khora_core::renderer::api::resource::{
    CpuTexture, ImageAspect, SampleCount, TextureColorSpace, TextureDescriptor, TextureDimension,
    TextureFormat, TextureId, TextureUsage, TextureViewDescriptor, TextureViewId,
};
use khora_core::renderer::GraphicsDevice;
use khora_core::residency::{DeviceClass, Residency, ResidencyError};
use khora_core::Runtime;

pub use gpu_texture::GpuTexture;
pub use texture_form::TextureForm;

use super::MadeOffFrame;
use crate::assets::AssetStore;
use crate::gpu::{Gpu, GpuReach};

/// A texture, as one GPU upload and a view per form a material reads it in.
pub struct TextureOnGpu;

impl Residency for TextureOnGpu {
    const NAME: &'static str = "gpu_texture_sync";
    const DEVICE: DeviceClass = DeviceClass::Gpu;
    type Source = CpuTexture;
    type Resident = GpuTexture;
    type Form = TextureForm;
    type Target<'a> = &'a dyn GraphicsDevice;

    fn target(runtime: &Runtime) -> Option<&dyn GraphicsDevice> {
        runtime
            .look_up::<Arc<dyn GraphicsDevice>>()
            .map(|device| &**device)
    }

    /// Uploads `texture` in `form`'s colour space and makes its view.
    ///
    /// The linear upload also allows its sRGB format as a view format where the
    /// device has view formats, so the sRGB form is a view of it; elsewhere the
    /// sRGB form is an upload of its own.
    fn make(
        texture: &CpuTexture,
        form: TextureForm,
        device: &mut &dyn GraphicsDevice,
    ) -> Result<GpuTexture, ResidencyError> {
        let linear = texture.format.with_color_space(TextureColorSpace::Linear);
        let srgb = texture.format.with_color_space(TextureColorSpace::Srgb);
        match form {
            TextureForm::Linear => {
                let view_formats = if srgb != linear && device.caps().view_formats {
                    vec![srgb]
                } else {
                    Vec::new()
                };
                upload(*device, texture, linear, view_formats)
            }
            TextureForm::Srgb => upload(*device, texture, srgb, Vec::new()),
        }
    }

    /// Returns [`TextureForm::Linear`] for the sRGB form on a device with view formats: a view of the linear form's texture.
    ///
    /// Without view formats (OpenGL, WebGL), or without a device, the sRGB
    /// form is a copy of its own.
    fn derives(form: TextureForm, runtime: &Runtime) -> Option<TextureForm> {
        let views = runtime
            .look_up::<Arc<dyn GraphicsDevice>>()
            .is_some_and(|device| device.caps().view_formats);
        match form {
            TextureForm::Srgb if views => Some(TextureForm::Linear),
            TextureForm::Linear | TextureForm::Srgb => None,
        }
    }

    /// Makes the sRGB view of `base`'s texture, owning no texture.
    fn derive(
        base: &GpuTexture,
        form: TextureForm,
        device: &mut &dyn GraphicsDevice,
    ) -> Result<GpuTexture, ResidencyError> {
        let format = match form {
            TextureForm::Srgb => base.format.with_color_space(TextureColorSpace::Srgb),
            TextureForm::Linear => base.format,
        };
        Ok(GpuTexture {
            texture: base.texture,
            view: view(*device, base.texture, Some(format))?,
            format: base.format,
            owns_texture: false,
        })
    }

    /// Gives back the view, and the texture when this copy owns it.
    fn release(texture: &GpuTexture, device: &mut &dyn GraphicsDevice) {
        if let Err(error) = device.destroy_texture_view(texture.view) {
            log::warn!("giving back a texture view: {error:?}");
        }
        if texture.owns_texture {
            if let Err(error) = device.destroy_texture(texture.texture) {
                log::warn!("giving back a texture: {error:?}");
            }
        }
    }
}

impl MadeOffFrame for TextureOnGpu {
    type Device = Gpu;

    fn copy_target<'a>(reach: &GpuReach<'a>, _store: &'a AssetStore) -> &'a dyn GraphicsDevice {
        reach.device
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

/// Uploads `texture` in `format`, viewable in `view_formats` too, and makes its view.
///
/// All or nothing: a texture whose pixels or view the device refuses is given back.
fn upload(
    device: &dyn GraphicsDevice,
    texture: &CpuTexture,
    format: TextureFormat,
    view_formats: Vec<TextureFormat>,
) -> Result<GpuTexture, ResidencyError> {
    let id = device
        .create_texture(&TextureDescriptor {
            label: Some(Cow::Borrowed("texture")),
            size: texture.size,
            mip_level_count: 1,
            sample_count: SampleCount::X1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsage::TEXTURE_BINDING | TextureUsage::COPY_DST,
            view_formats: Cow::Owned(view_formats),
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
        .and_then(|()| view(device, id, None));
    match made {
        Ok(view) => Ok(GpuTexture {
            texture: id,
            view,
            format,
            owns_texture: true,
        }),
        Err(refusal) => {
            if let Err(error) = device.destroy_texture(id) {
                log::warn!("giving back a texture whose upload failed: {error:?}");
            }
            Err(refusal)
        }
    }
}

/// Makes a view of `texture`, reading it in `format` (`None`: the texture's own).
fn view(
    device: &dyn GraphicsDevice,
    texture: TextureId,
    format: Option<TextureFormat>,
) -> Result<TextureViewId, ResidencyError> {
    device
        .create_texture_view(
            texture,
            &TextureViewDescriptor {
                label: Some(Cow::Borrowed("texture_view")),
                format,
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
