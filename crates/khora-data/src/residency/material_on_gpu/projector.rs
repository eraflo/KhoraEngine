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

//! The material projection: one material built into a [`GpuMaterial`] on the
//! device, binding its textures' shared copies, and what decides its variant.

use khora_core::asset::{AlphaMode, AssetUUID, Material};
use khora_core::math::LinearRgba;
use khora_core::renderer::api::command::BindGroupDescriptor;
use khora_core::renderer::api::material::bindings::flag;
use khora_core::renderer::api::material::{
    fill_material_bind_group_entries, GpuMaterial, MaterialGpuBindings, MaterialUniforms,
};
use khora_core::renderer::api::pipeline::LayoutKey;
use khora_core::renderer::api::resource::{
    BufferDescriptor, BufferUsage, SamplerId, TextureViewId,
};
use khora_core::renderer::api::shader::ShaderVariantKey;
use khora_core::renderer::traits::PipelineSystem;
use khora_core::renderer::GraphicsDevice;
use khora_core::residency::{Form, ResidencyError};
use khora_core::sync::RwLockExt;

use super::uploads::MaterialUploads;
use super::GPU_MATERIAL_SYNC;
use crate::assets::AssetStore;
use crate::residency::{GpuTexture, TextureForm};

/// What a material is made on: the device, its layouts, the shared sampler and the store of its textures' copies.
pub struct MaterialProjector<'a> {
    /// The graphics device.
    pub device: &'a dyn GraphicsDevice,
    /// The pipeline system, for the group-2 layout of the material's variant.
    pub pipelines: &'a dyn PipelineSystem,
    /// The sampler every material binds.
    pub sampler: SamplerId,
    /// The asset store, holding the `GpuTexture` copies a material binds.
    pub store: &'a AssetStore,
}

impl MaterialProjector<'_> {
    /// Builds a [`GpuMaterial`] from a material, binding its textures' shared copies.
    ///
    /// All or nothing: on a refusal, the uniform buffer this build made is
    /// given back; the textures are their copies', left alone.
    ///
    /// # Errors
    ///
    /// A [`ResidencyError`] when a texture's copy is not on the GPU, or the
    /// device refuses the uniform buffer, the layout or the bind group.
    pub(super) fn build(&self, material: &dyn Material) -> Result<GpuMaterial, ResidencyError> {
        let variant = material_variant(material);
        let mut uploads = MaterialUploads::new(self.device);

        let emissive = material.emissive_color();
        let uniforms = MaterialUniforms {
            base_color: material.base_color(),
            emissive: LinearRgba::new(emissive.r, emissive.g, emissive.b, 1.0),
            ambient: material.ambient_color(),
            pbr_factors: [
                material.metallic(),
                material.roughness(),
                alpha_mask_cutoff(material.alpha_mode()),
                0.0,
            ],
            specular: {
                let color = material.specular_color();
                [color.r, color.g, color.b, material.specular()]
            },
        };

        let [base_color, metallic_roughness, normal, emissive, occlusion, specular, specular_color] =
            texture_slots(material);
        let base_color = self.view_of(base_color)?;
        let metallic_roughness = self.view_of(metallic_roughness)?;
        let normal = self.view_of(normal)?;
        let emissive = self.view_of(emissive)?;
        let occlusion = self.view_of(occlusion)?;
        let specular = self.view_of(specular)?;
        let specular_color = self.view_of(specular_color)?;

        let uniform_buffer = self
            .device
            .create_buffer_with_data(
                &BufferDescriptor {
                    label: Some("Material Uniform Buffer".into()),
                    size: std::mem::size_of::<MaterialUniforms>() as u64,
                    usage: BufferUsage::UNIFORM | BufferUsage::COPY_DST,
                    mapped_at_creation: false,
                },
                bytemuck::bytes_of(&uniforms),
            )
            .map_err(|error| refused("its uniform buffer", &error))?;
        uploads.buffer(uniform_buffer);

        let bindings = MaterialGpuBindings {
            uniform_buffer,
            base_color,
            metallic_roughness,
            normal,
            emissive,
            occlusion,
            specular,
            specular_color,
            sampler: self.sampler,
        };

        // The bind group MUST be built against the same `(Material, variant)`
        // layout the lit pipeline declares at group 2, so the two are
        // byte-for-byte identical.
        let layout = self
            .pipelines
            .layout(self.device, LayoutKey::Material, &variant)
            .map_err(|error| refused("its group-2 layout", &error))?;

        let mut entries = Vec::with_capacity(9);
        fill_material_bind_group_entries(&bindings, &mut entries);
        let bind_group = self
            .device
            .create_bind_group(&BindGroupDescriptor {
                label: Some("Material Bind Group"),
                layout,
                entries: &entries,
            })
            .map_err(|error| refused("its bind group", &error))?;

        uploads.keep();
        Ok(GpuMaterial {
            uniform_buffer,
            base_color_view: base_color,
            metallic_roughness_view: metallic_roughness,
            normal_view: normal,
            emissive_view: emissive,
            occlusion_view: occlusion,
            specular_view: specular,
            specular_color_view: specular_color,
            sampler: self.sampler,
            bind_group,
            variant,
            double_sided: material.double_sided(),
            // Only `Blend` needs the transparent pipeline + sorted pass; `Mask`
            // discards in the shader and stays opaque.
            blend: matches!(material.alpha_mode(), AlphaMode::Blend),
        })
    }

    /// Returns the view of the copy of a slot's texture in its slot's form; `None` for an empty slot.
    fn view_of(
        &self,
        (texture, form): (Option<AssetUUID>, TextureForm),
    ) -> Result<Option<TextureViewId>, ResidencyError> {
        let Some(uuid) = texture else {
            return Ok(None);
        };
        self.store
            .store::<GpuTexture>()
            .read_recovered()
            .get(&AssetUUID::form_of(uuid, form.label()))
            .map(|copy| Some(copy.view))
            .ok_or_else(|| {
                ResidencyError::refused(
                    GPU_MATERIAL_SYNC,
                    format!("its texture {uuid:?} has no {form:?} copy on the GPU"),
                )
            })
    }
}

/// Returns each texture slot of `material`, in the bind order, with the form it reads its texture in.
///
/// Colour maps read as sRGB; data maps (normal, metallic-roughness, occlusion,
/// specular strength) stay linear, or the lighting is wrong.
pub(super) fn texture_slots(material: &dyn Material) -> [(Option<AssetUUID>, TextureForm); 7] {
    use TextureForm::{Linear, Srgb};
    [
        (material.base_color_texture(), Srgb),
        (material.metallic_roughness_texture(), Linear),
        (material.normal_map(), Linear),
        (material.emissive_texture(), Srgb),
        (material.occlusion_map(), Linear),
        (material.specular_texture(), Linear),
        (material.specular_color_texture(), Srgb),
    ]
}

/// Returns the refusal of a material whose `what` the device refused.
fn refused(what: &str, error: &dyn std::fmt::Debug) -> ResidencyError {
    ResidencyError::refused(
        GPU_MATERIAL_SYNC,
        format!("the device refused {what}: {error:?}"),
    )
}

/// Returns the alpha below which the shader discards a fragment
/// (`pbr_factors.z`).
///
/// Only [`AlphaMode::Mask`] masks; the others give `0.0`, which no alpha is
/// below.
fn alpha_mask_cutoff(mode: AlphaMode) -> f32 {
    match mode {
        AlphaMode::Mask(cutoff) => cutoff,
        AlphaMode::Opaque | AlphaMode::Blend => 0.0,
    }
}

/// Returns a material's [`ShaderVariantKey`]: one `HAS_*` flag per declared
/// texture.
///
/// The one place the flags are derived, so the layout, the WGSL `#ifdef`s and
/// the bind group agree.
fn material_variant(material: &dyn Material) -> ShaderVariantKey {
    let mut variant = ShaderVariantKey::empty();
    if material.base_color_texture().is_some() {
        variant = variant.flag(flag::HAS_BASE_COLOR_TEXTURE);
    }
    if material.metallic_roughness_texture().is_some() {
        variant = variant.flag(flag::HAS_METALLIC_ROUGHNESS_TEXTURE);
    }
    if material.normal_map().is_some() {
        variant = variant.flag(flag::HAS_NORMAL_MAP);
    }
    if material.emissive_texture().is_some() {
        variant = variant.flag(flag::HAS_EMISSIVE_TEXTURE);
    }
    if material.occlusion_map().is_some() {
        variant = variant.flag(flag::HAS_OCCLUSION_MAP);
    }
    if material.specular_texture().is_some() {
        variant = variant.flag(flag::HAS_SPECULAR_MAP);
    }
    if material.specular_color_texture().is_some() {
        variant = variant.flag(flag::HAS_SPECULAR_COLOR_MAP);
    }
    variant
}

#[cfg(test)]
mod tests {
    use khora_core::asset::{AlphaMode, Asset, AssetHandle, AssetUUID, Material, StandardMaterial};
    use khora_core::math::LinearRgba;
    use khora_core::renderer::api::material::bindings::flag;
    use khora_core::renderer::api::material::{GpuMaterial, MaterialUniforms};
    use khora_core::renderer::api::resource::{
        CpuTexture, SamplerId, TextureFormat, TextureId, TextureViewId,
    };
    use khora_core::residency::{Form, Needed, Residency};
    use khora_core::sync::RwLockExt;

    use super::{alpha_mask_cutoff, material_variant, MaterialProjector};
    use crate::assets::AssetStore;
    use crate::gpu::tests::device::{BoundEntry, LayoutOnlyPipelines, RecordingDevice};
    use crate::residency::{GpuTexture, MaterialOnGpu, TextureForm};

    #[test]
    fn alpha_mask_cutoff_only_masks_for_mask_mode() {
        assert_eq!(alpha_mask_cutoff(AlphaMode::Opaque), 0.0);
        assert_eq!(alpha_mask_cutoff(AlphaMode::Blend), 0.0);
        assert_eq!(alpha_mask_cutoff(AlphaMode::Mask(0.3)), 0.3);
    }

    #[test]
    fn material_variant_sets_occlusion_flag_when_declared() {
        let plain = StandardMaterial::default();
        assert!(!material_variant(&plain).has_flag(flag::HAS_OCCLUSION_MAP));

        let with_ao = StandardMaterial {
            occlusion_map: Some(AssetUUID::new_v5("textures/ao.png")),
            ..Default::default()
        };
        assert!(material_variant(&with_ao).has_flag(flag::HAS_OCCLUSION_MAP));
    }

    // --- KHR_materials_specular -------------------------------------------

    /// Stores by hand, in `store`, the GPU copy of the texture `uuid` in `form`, a view `view` of the texture `texture`.
    fn place_texture(
        store: &AssetStore,
        uuid: AssetUUID,
        form: TextureForm,
        texture: TextureId,
        view: TextureViewId,
    ) {
        store.store::<GpuTexture>().write_recovered().insert(
            AssetUUID::form_of(uuid, form.label()),
            AssetHandle::new(GpuTexture {
                texture,
                view,
                owns_texture: form == TextureForm::Linear,
                format: TextureFormat::Rgba8Unorm,
            }),
        );
    }

    /// Makes `material` on a recording device, its textures' copies read in `store`.
    fn project(
        material: impl Material,
        store: &AssetStore,
        device: &RecordingDevice,
    ) -> GpuMaterial {
        let pipelines = LayoutOnlyPipelines;
        let mut projector = MaterialProjector {
            device,
            pipelines: &pipelines,
            sampler: SamplerId(1000),
            store,
        };
        let material: Box<dyn Material> = Box::new(material);
        MaterialOnGpu::make(&material, (), &mut projector).expect("the material is made")
    }

    /// The `MaterialUniforms` the projection uploaded (its one data buffer).
    fn uploaded_uniforms(device: &RecordingDevice) -> MaterialUniforms {
        let buffers = device.buffers_with_data();
        assert_eq!(buffers.len(), 1, "one uniform buffer per material");
        assert_eq!(
            buffers[0].len(),
            std::mem::size_of::<MaterialUniforms>(),
            "the uniform buffer holds a whole MaterialUniforms"
        );
        bytemuck::pod_read_unaligned(&buffers[0])
    }

    #[test]
    fn material_variant_sets_each_specular_flag_when_its_map_is_declared() {
        let plain = StandardMaterial::default();
        assert!(!material_variant(&plain).has_flag(flag::HAS_SPECULAR_MAP));
        assert!(!material_variant(&plain).has_flag(flag::HAS_SPECULAR_COLOR_MAP));

        let strength = StandardMaterial {
            specular_texture: Some(AssetUUID::new_v5("textures/specular.png")),
            ..Default::default()
        };
        assert!(material_variant(&strength).has_flag(flag::HAS_SPECULAR_MAP));
        assert!(!material_variant(&strength).has_flag(flag::HAS_SPECULAR_COLOR_MAP));

        let colour = StandardMaterial {
            specular_color_texture: Some(AssetUUID::new_v5("textures/specular_color.png")),
            ..Default::default()
        };
        assert!(!material_variant(&colour).has_flag(flag::HAS_SPECULAR_MAP));
        assert!(material_variant(&colour).has_flag(flag::HAS_SPECULAR_COLOR_MAP));
    }

    #[test]
    fn the_projection_writes_the_specular_colour_and_strength_into_the_uniform() {
        let material = StandardMaterial {
            specular: 0.25,
            specular_color: LinearRgba::new(0.5, 0.6, 0.7, 1.0),
            ..Default::default()
        };
        let device = RecordingDevice::default();
        project(material, &AssetStore::new(), &device);

        assert_eq!(
            uploaded_uniforms(&device).specular,
            [0.5, 0.6, 0.7, 0.25],
            "rgb = specular colour, a = specular strength"
        );
    }

    #[test]
    fn the_projection_writes_specular_one_and_white_for_a_default_material() {
        let device = RecordingDevice::default();
        project(StandardMaterial::default(), &AssetStore::new(), &device);

        assert_eq!(uploaded_uniforms(&device).specular, [1.0, 1.0, 1.0, 1.0]);
    }

    /// **The specular map is needed linear, the specular colour map sRGB.**
    ///
    /// The strength map is data, read as stored; the colour map is a colour.
    #[test]
    fn the_specular_map_is_needed_linear_and_the_specular_colour_map_srgb() {
        let strength = AssetUUID::new_v5("textures/specular.png");
        let colour = AssetUUID::new_v5("textures/specular_color.png");
        let material: Box<dyn Material> = Box::new(StandardMaterial {
            specular_texture: Some(strength),
            specular_color_texture: Some(colour),
            ..Default::default()
        });

        let mut needed = Vec::new();
        MaterialOnGpu::needs(&material, &mut needed);

        let kind = <CpuTexture as Asset>::KIND;
        assert!(
            needed.contains(&Needed::in_form(
                kind,
                strength,
                TextureForm::Linear.label()
            )),
            "the specular strength map is data: linear: {needed:?}"
        );
        assert!(
            needed.contains(&Needed::in_form(kind, colour, TextureForm::Srgb.label())),
            "the specular colour map is a colour: sRGB: {needed:?}"
        );
        assert_eq!(needed.len(), 2, "one texture per slot: {needed:?}");
    }

    /// **A made material binds the shared views of its specular maps, and makes no texture.**
    ///
    /// The views are the textures' GPU copies in the store, each in the form
    /// its slot reads: the material binds them and uploads nothing.
    #[test]
    fn a_made_material_binds_its_specular_maps_shared_views() {
        let strength = AssetUUID::new_v5("textures/specular.png");
        let colour = AssetUUID::new_v5("textures/specular_color.png");
        let store = AssetStore::new();
        let (strength_view, colour_view) = (TextureViewId(71), TextureViewId(72));
        place_texture(
            &store,
            strength,
            TextureForm::Linear,
            TextureId(81),
            strength_view,
        );
        place_texture(
            &store,
            colour,
            TextureForm::Srgb,
            TextureId(82),
            colour_view,
        );
        let material = StandardMaterial {
            specular_texture: Some(strength),
            specular_color_texture: Some(colour),
            ..Default::default()
        };
        let device = RecordingDevice::default();
        let gpu = project(material, &store, &device);

        assert!(gpu.variant.has_flag(flag::HAS_SPECULAR_MAP));
        assert!(gpu.variant.has_flag(flag::HAS_SPECULAR_COLOR_MAP));
        assert_eq!(
            gpu.specular_view,
            Some(strength_view),
            "the linear copy's view"
        );
        assert_eq!(
            gpu.specular_color_view,
            Some(colour_view),
            "the sRGB copy's view"
        );
        assert!(
            device.textures().is_empty() && device.views().is_empty(),
            "a material makes no texture nor view of its own"
        );

        let bind_groups = device.bind_groups();
        assert_eq!(bind_groups.len(), 1, "one bind group per material");
        assert_eq!(
            bind_groups[0],
            vec![
                BoundEntry {
                    binding: 0,
                    view: None
                },
                BoundEntry {
                    binding: 6,
                    view: Some(strength_view)
                },
                BoundEntry {
                    binding: 7,
                    view: Some(colour_view)
                },
                BoundEntry {
                    binding: 8,
                    view: None
                },
            ],
            "uniform, specular at 6, specular colour at 7, sampler at 8"
        );
    }
}
