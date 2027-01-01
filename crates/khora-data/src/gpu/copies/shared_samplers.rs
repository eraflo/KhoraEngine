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

//! [`SharedSamplers`]: the samplers every GPU copy binds, made once with the device.

use std::borrow::Cow;

use khora_core::renderer::api::resource::{
    AddressMode, FilterMode, MipmapFilterMode, SamplerDescriptor, SamplerId,
};
use khora_core::renderer::error::ResourceError;
use khora_core::renderer::GraphicsDevice;

/// The samplers the GPU copies share, a runtime resource made where the device is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SharedSamplers {
    /// Linear filtering, repeating in every direction.
    pub linear_repeat: SamplerId,
}

impl SharedSamplers {
    /// Makes the shared samplers on `device`.
    ///
    /// # Errors
    ///
    /// The [`ResourceError`] of a sampler the device refused.
    pub fn make(device: &dyn GraphicsDevice) -> Result<Self, ResourceError> {
        let linear_repeat = device.create_sampler(&SamplerDescriptor {
            label: Some(Cow::Borrowed("khora_linear_repeat")),
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            address_mode_w: AddressMode::Repeat,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            mipmap_filter: MipmapFilterMode::Linear,
            lod_min_clamp: 0.0,
            lod_max_clamp: 100.0,
            compare: None,
            anisotropy_clamp: 1,
            border_color: None,
        })?;
        Ok(Self { linear_repeat })
    }
}

#[cfg(test)]
mod tests {
    use khora_testkit::{FakeGpu, GpuKind};

    use super::SharedSamplers;

    #[test]
    fn the_shared_samplers_are_made_once_on_the_device() {
        let gpu = FakeGpu::new();
        let samplers = SharedSamplers::make(&gpu).expect("the device makes samplers");
        let made = gpu.made_of(GpuKind::Sampler);
        let made: Vec<_> = made.iter().map(|sampler| sampler.id).collect();
        assert_eq!(made, vec![samplers.linear_repeat.0]);
    }

    #[test]
    fn a_device_refusing_samplers_makes_no_shared_samplers() {
        let gpu = FakeGpu::new();
        gpu.refuse_when(|ask| ask.makes(&[GpuKind::Sampler]));
        assert!(SharedSamplers::make(&gpu).is_err());
    }
}
