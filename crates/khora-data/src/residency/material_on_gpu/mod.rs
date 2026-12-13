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

//! The material residency, `gpu_material_sync`: each material named in the
//! world made on the GPU (its uniform buffer and group-2 bind group) under its
//! uuid, binding the shared copies of its textures, each in the form its slot
//! reads it in.
//!
//! The build of one GPU material sits in `projector`; what a build made, given
//! back unless it succeeds, in `uploads`.

mod projector;
mod uploads;

use std::sync::Arc;

use khora_core::asset::{Asset, AssetUUID, Material};
use khora_core::renderer::api::material::GpuMaterial;
use khora_core::renderer::api::resource::CpuTexture;
use khora_core::renderer::traits::PipelineSystem;
use khora_core::renderer::GraphicsDevice;
use khora_core::residency::{DeviceClass, Form, Needed, Residency, ResidencyError};
use khora_core::Runtime;

use crate::assets::AssetStore;
use crate::gpu::{Gpu, GpuReach, SharedSamplers};
use crate::residency::{Copies, MadeOffFrame, TextureOnGpu};
use projector::texture_slots;
pub use projector::MaterialProjector;

/// The material residency's name: its `DataSystem`'s.
const GPU_MATERIAL_SYNC: &str = "gpu_material_sync";

/// A material, as its uniform buffer and group-2 bind group on the GPU, binding its textures' shared copies.
pub struct MaterialOnGpu;

impl Residency for MaterialOnGpu {
    const NAME: &'static str = GPU_MATERIAL_SYNC;
    const DEVICE: DeviceClass = DeviceClass::Gpu;
    type Source = Box<dyn Material>;
    type Resident = GpuMaterial;
    type Form = ();
    type Target<'a> = MaterialProjector<'a>;

    fn target(runtime: &Runtime) -> Option<MaterialProjector<'_>> {
        Some(MaterialProjector {
            device: &**runtime.look_up::<Arc<dyn GraphicsDevice>>()?,
            pipelines: &**runtime.look_up::<Arc<dyn PipelineSystem>>()?,
            sampler: runtime.look_up::<SharedSamplers>()?.linear_repeat,
            copies: Copies::of(runtime.look_up::<AssetStore>()?),
        })
    }

    fn make(
        _uuid: AssetUUID,
        material: &Self::Source,
        _form: (),
        projector: &mut MaterialProjector<'_>,
    ) -> Result<GpuMaterial, ResidencyError> {
        projector.build(material.as_ref())
    }

    /// Appends each slot's texture, in the form its slot reads it: a colour map as sRGB, a data map as linear.
    fn needs(material: &Self::Source, out: &mut Vec<Needed>) {
        out.extend(
            texture_slots(material.as_ref())
                .into_iter()
                .filter_map(|(texture, form)| {
                    texture.map(|uuid| {
                        Needed::in_form(<CpuTexture as Asset>::KIND, uuid, form.label())
                    })
                }),
        );
    }

    /// Gives back its bind group and uniform buffer: the views are its textures' copies'.
    fn release(material: &GpuMaterial, projector: &mut MaterialProjector<'_>) {
        if let Err(error) = projector.device.destroy_bind_group(material.bind_group) {
            log::warn!("{GPU_MATERIAL_SYNC}: giving back a bind group: {error:?}");
        }
        if let Err(error) = projector.device.destroy_buffer(material.uniform_buffer) {
            log::warn!("{GPU_MATERIAL_SYNC}: giving back a uniform buffer: {error:?}");
        }
    }
}

impl MadeOffFrame for MaterialOnGpu {
    type Device = Gpu;

    fn copy_target<'a>(reach: &GpuReach<'a>, copies: Copies<'a>) -> MaterialProjector<'a> {
        MaterialProjector {
            device: reach.device,
            pipelines: reach.pipelines,
            sampler: reach.samplers.linear_repeat,
            copies,
        }
    }
}

crate::register_residency!(
    MaterialOnGpu,
    wanted = Named,
    after = [TextureOnGpu::NAME],
    off_frame = Gpu
);

#[cfg(test)]
mod tests;
