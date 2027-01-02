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

//! The direct dependencies of an asset, read from its bytes while the index is built.
//!
//! See the book: concepts/assets.md, "Dependency tracking".

use khora_core::asset::{AssetKind, AssetUUID};

use crate::asset::decoding::decoder_registration::{DecoderRegistration, DependenciesOf};

/// Returns the dependency reader of the decoder registration of `kind`, `None` when it has none.
///
/// A registration is the one canonical decoder of its kind, so a kind has at
/// most one reader ([`check_decoder_registrations`](crate::asset::check_decoder_registrations)). The index builder reads a file's bytes only for a kind with
/// a reader: a texture or a sound is never opened.
pub fn dependency_reader(kind: AssetKind) -> Option<DependenciesOf> {
    inventory::iter::<DecoderRegistration>
        .into_iter()
        .filter(|registration| registration.kind == kind)
        .find_map(|registration| registration.dependencies_of)
}

/// Returns the direct asset dependencies encoded in `bytes`, a file of `kind` at `path`.
///
/// Read by the [reader](dependency_reader) of the kind. A dependency the bytes
/// name by path is the UUID `uuid_of` gives that path, a forward-slash path
/// under `assets/`: pass the resolution the index gives its own files, so a
/// dependency names the UUID its target is indexed under. Deduplicated and
/// sorted, so the index stays byte-deterministic. A kind with no reader, or
/// bytes that do not decode, give an empty list (the latter logged at `warn`):
/// one corrupt asset never aborts the index build.
pub fn extract_dependencies(
    kind: AssetKind,
    path: &str,
    bytes: &[u8],
    uuid_of: &dyn Fn(&str) -> AssetUUID,
) -> Vec<AssetUUID> {
    let Some(read) = dependency_reader(kind) else {
        return Vec::new();
    };
    let mut deps = read(path, bytes, uuid_of);
    deps.sort();
    deps.dedup();
    deps
}

#[cfg(test)]
mod tests {
    use super::*;
    use khora_core::asset::{kinds, AssetUUID, StandardMaterial};
    use khora_data::scene::material_to_json;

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
    fn unhandled_type_yields_empty() {
        // Textures, scenes, etc. are not parsed for outbound references.
        assert!(extract(kinds::TEXTURE, "a/b.dat", b"\x89PNG\r\n").is_empty());
        assert!(extract(kinds::SCENE, "a/b.dat", b"(entities: [])").is_empty());
        assert!(extract(kinds::MESH, "a/b.dat", b"glTF binary").is_empty());
    }

    mod reader_tests {
        use std::collections::BTreeSet;

        use super::super::*;
        use super::{kinds, material_to_kmat, StandardMaterial};
        use crate::asset::decoding::decoder_registration::DecoderRegistration;

        /// The key of the material fixture under `assets/`.
        const MATERIAL_PATH: &str = "materials/wood.kmat";

        /// The key of the script fixture under `assets/`, a module of the script folder.
        const SCRIPT_PATH: &str = "scripts/ai/guard.erg";

        /// Resolves `path` to a UUID that is no path's default, so a dependency shows it came through `uuid_of`.
        fn resolved(path: &str) -> AssetUUID {
            AssetUUID::new_v5(&format!("resolved/{path}"))
        }

        /// Returns a `.kmat` naming two textures, one in two slots, and its dependencies, sorted.
        fn textured_material() -> (Vec<u8>, Vec<AssetUUID>) {
            let base = AssetUUID::new_v5("textures/base.png");
            let normal = AssetUUID::new_v5("textures/normal.png");
            let material = StandardMaterial {
                base_color_texture: Some(base),
                metallic_roughness_texture: Some(base),
                normal_map: Some(normal),
                ..Default::default()
            };
            let mut expected = vec![base, normal];
            expected.sort();
            (material_to_kmat(&material), expected)
        }

        /// Returns a module importing two others, one twice, and its dependencies by [`resolved`], sorted.
        fn importing_module() -> (&'static [u8], Vec<AssetUUID>) {
            let source: &'static [u8] = br#"import "combat/damage.erg";
                                            import "shared.erg";
                                            import "combat/damage.erg";
                                            fn void Main() { }"#;
            let mut expected = vec![
                resolved("scripts/combat/damage.erg"),
                resolved("scripts/shared.erg"),
            ];
            expected.sort();
            (source, expected)
        }

        /// Returns the reader the registration of `kind` gives, failing when it gives none.
        fn registered_reader(kind: AssetKind) -> DependenciesOf {
            inventory::iter::<DecoderRegistration>
                .into_iter()
                .find(|registration| registration.kind == kind)
                .unwrap_or_else(|| panic!("a decoder of `{}` is registered", kind.name()))
                .dependencies_of
                .unwrap_or_else(|| panic!("the `{}` registration has no reader", kind.name()))
        }

        /// Returns what `reader` reads in `bytes`, sorted and deduplicated as the index keeps it.
        fn read_with(reader: DependenciesOf, path: &str, bytes: &[u8]) -> Vec<AssetUUID> {
            let mut deps = reader(path, bytes, &resolved);
            deps.sort();
            deps.dedup();
            deps
        }

        /// **Only the material and script registrations read dependencies**, and
        /// they read what the index lists for a material's textures and a module's imports.
        #[test]
        fn index_dependencies_come_from_decoder_registrations() {
            let with_reader: BTreeSet<&str> = inventory::iter::<DecoderRegistration>
                .into_iter()
                .filter(|registration| registration.dependencies_of.is_some())
                .map(|registration| registration.kind.name())
                .collect();
            assert_eq!(
                with_reader,
                BTreeSet::from([kinds::MATERIAL.name(), kinds::SCRIPT.name()]),
                "every other registered kind has no reader"
            );

            let (kmat, textures) = textured_material();
            let read = read_with(registered_reader(kinds::MATERIAL), MATERIAL_PATH, &kmat);
            assert_eq!(read, textures, "a material depends on its textures");

            let (module, imports) = importing_module();
            let read = read_with(registered_reader(kinds::SCRIPT), SCRIPT_PATH, module);
            assert_eq!(read, imports, "a module depends on the modules it imports");
        }

        /// **The reader of a kind is that of its decoder registrations**: material
        /// and script have one; the kinds whose files name no asset have none.
        #[test]
        fn dependency_reader_is_that_of_the_registrations_of_the_kind() {
            for kind in [kinds::MATERIAL, kinds::SCRIPT] {
                assert!(
                    dependency_reader(kind).is_some(),
                    "`{}` has a reader",
                    kind.name()
                );
            }
            for kind in [
                kinds::TEXTURE,
                kinds::FONT,
                kinds::SHADER,
                kinds::STAMP,
                kinds::SCENE,
                kinds::MESH,
                kinds::SOUND,
            ] {
                assert!(
                    dependency_reader(kind).is_none(),
                    "`{}` has no reader",
                    kind.name()
                );
            }
        }

        /// **`extract_dependencies` lists what the reader of the kind reads**,
        /// sorted and deduplicated, through the given `uuid_of`.
        #[test]
        fn extract_dependencies_lists_what_the_reader_of_the_kind_reads() {
            let (kmat, textures) = textured_material();
            let reader = dependency_reader(kinds::MATERIAL).expect("a material has a reader");
            assert_eq!(read_with(reader, MATERIAL_PATH, &kmat), textures);
            assert_eq!(
                extract_dependencies(kinds::MATERIAL, MATERIAL_PATH, &kmat, &resolved),
                textures
            );

            let (module, imports) = importing_module();
            let reader = dependency_reader(kinds::SCRIPT).expect("a script has a reader");
            assert_eq!(read_with(reader, SCRIPT_PATH, module), imports);
            assert_eq!(
                extract_dependencies(kinds::SCRIPT, SCRIPT_PATH, module, &resolved),
                imports
            );
        }
    }
}
