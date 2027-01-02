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

//! What a `.kmat` material depends on: the textures it names.

use khora_core::asset::AssetUUID;

use super::decode_material;

/// Collects the texture UUIDs a `.kmat` material references, possibly repeated.
///
/// The material's [dependency reader](crate::asset::DependenciesOf): a texture
/// is named by its UUID, so neither the path nor `uuid_of` is read. A material
/// that does not decode contributes nothing, with a `warn`.
pub(super) fn material_dependencies(
    _path: &str,
    bytes: &[u8],
    _uuid_of: &dyn Fn(&str) -> AssetUUID,
) -> Vec<AssetUUID> {
    let Some(material) = decode_material(bytes) else {
        log::warn!("asset index: skipping unreadable material while extracting dependencies");
        return Vec::new();
    };

    material.textures()
}

#[cfg(test)]
mod tests {
    use khora_core::asset::{kinds, AssetKind, AssetUUID, StandardMaterial};
    use khora_data::scene::material_to_json;

    use crate::asset::extract_dependencies;

    /// Renders a `StandardMaterial` as the `.kmat` RON bytes the decoder
    /// consumes (the `{ type_name, material }` value tree, RON-encoded).
    fn material_to_kmat(material: &StandardMaterial) -> Vec<u8> {
        let json = material_to_json(material).expect("material should serialize to JSON");
        ron::ser::to_string(&json)
            .expect("material JSON should encode to RON")
            .into_bytes()
    }

    /// Extracts with every path on its `new_v5` default, as an index with no registry.
    fn extract(kind: AssetKind, path: &str, bytes: &[u8]) -> Vec<AssetUUID> {
        extract_dependencies(kind, path, bytes, &AssetUUID::new_v5)
    }

    #[test]
    fn material_with_two_textures_yields_both_sorted_deduped() {
        let base = AssetUUID::new_v5("textures/base.png");
        let normal = AssetUUID::new_v5("textures/normal.png");
        let material = StandardMaterial {
            base_color_texture: Some(base),
            // Reuse the base-color texture in a second slot to exercise dedup.
            metallic_roughness_texture: Some(base),
            normal_map: Some(normal),
            ..Default::default()
        };

        let deps = extract(
            kinds::MATERIAL,
            "materials/m.kmat",
            &material_to_kmat(&material),
        );

        let mut expected = vec![base, normal];
        expected.sort();
        assert_eq!(deps, expected, "deps must contain both textures, deduped");
        assert_eq!(deps.len(), 2, "the reused texture appears once");
        assert!(deps.windows(2).all(|w| w[0] <= w[1]), "deps must be sorted");
    }

    #[test]
    fn material_lists_its_occlusion_and_both_specular_textures() {
        let occlusion = AssetUUID::new_v5("textures/ao.png");
        let specular = AssetUUID::new_v5("textures/specular.png");
        let specular_color = AssetUUID::new_v5("textures/specular_color.png");
        let material = StandardMaterial {
            occlusion_map: Some(occlusion),
            specular_texture: Some(specular),
            specular_color_texture: Some(specular_color),
            ..Default::default()
        };

        let deps = extract(
            kinds::MATERIAL,
            "materials/m.kmat",
            &material_to_kmat(&material),
        );

        let mut expected = vec![occlusion, specular, specular_color];
        expected.sort();
        assert_eq!(deps, expected, "occlusion, specular and specular colour");
    }

    #[test]
    fn material_lists_every_texture_slot_of_a_kmat() {
        let slots: Vec<AssetUUID> = [
            "base", "mr", "normal", "emissive", "ao", "specular", "spec_col",
        ]
        .iter()
        .map(|name| AssetUUID::new_v5(&format!("textures/{name}.png")))
        .collect();
        let material = StandardMaterial {
            base_color_texture: Some(slots[0]),
            metallic_roughness_texture: Some(slots[1]),
            normal_map: Some(slots[2]),
            emissive_texture: Some(slots[3]),
            occlusion_map: Some(slots[4]),
            specular_texture: Some(slots[5]),
            specular_color_texture: Some(slots[6]),
            ..Default::default()
        };

        let deps = extract(
            kinds::MATERIAL,
            "materials/m.kmat",
            &material_to_kmat(&material),
        );

        let mut expected = slots;
        expected.sort();
        assert_eq!(deps, expected, "every set slot is a dependency");
    }

    #[test]
    fn material_without_textures_yields_empty() {
        let material = StandardMaterial::default();
        let deps = extract(
            kinds::MATERIAL,
            "materials/m.kmat",
            &material_to_kmat(&material),
        );
        assert!(
            deps.is_empty(),
            "an untextured material has no dependencies"
        );
    }

    #[test]
    fn corrupt_material_yields_empty_without_panic() {
        let deps = extract(kinds::MATERIAL, "a/b.dat", b"this is not a valid kmat");
        assert!(deps.is_empty(), "a corrupt material contributes no deps");
    }
}
