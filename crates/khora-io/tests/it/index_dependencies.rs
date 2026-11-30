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

//! An indexed project lists a file's dependencies through the reader its kind's decoder registration gives.

use std::path::Path;

use khora_core::asset::{asset_key, AssetMetadata, AssetUUID, StandardMaterial};
use khora_io::asset::{DecoderRegistration, IndexBuilder};

khora_core::register_asset_kind!(
    /// Test files listing, one per line, the paths of the assets they depend on (`*.kdeplist`).
    const DEPENDENCY_LIST = "kdeplist"
);

/// Reads each non-empty line of a dependency list as the path of an asset it depends on.
fn list_dependencies(
    _path: &str,
    bytes: &[u8],
    uuid_of: &dyn Fn(&str) -> AssetUUID,
) -> Vec<AssetUUID> {
    std::str::from_utf8(bytes)
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(uuid_of)
        .collect()
}

// A kind no engine decoder knows, read only for its dependencies: the index
// must find its reader through the registration, not through its name.
inventory::submit! {
    DecoderRegistration {
        kind: DEPENDENCY_LIST,
        register: |_| {},
        dependencies_of: Some(list_dependencies),
    }
}

/// Writes `bytes` at the forward-slash path `rel` under `root`.
fn write(root: &Path, rel: &str, bytes: &[u8]) {
    let at = root.join(rel);
    std::fs::create_dir_all(at.parent().expect("a file has a folder")).expect("a folder");
    std::fs::write(at, bytes).expect("a file is written");
}

/// Returns the `.kmat` RON bytes of `material`, as the material decoder reads them.
fn kmat(material: &StandardMaterial) -> Vec<u8> {
    let json = khora_data::scene::material_to_json(material).expect("a material as JSON");
    ron::ser::to_string(&json)
        .expect("a material as RON")
        .into_bytes()
}

/// Returns the dependencies of the entry whose key is `key`.
fn dependencies_of<'a>(metadata: &'a [AssetMetadata], key: &str) -> &'a [AssetUUID] {
    &metadata
        .iter()
        .find(|entry| asset_key(&entry.source_path) == key)
        .unwrap_or_else(|| panic!("{key} is indexed: {metadata:#?}"))
        .dependencies
}

/// **The index reads the dependencies of a file whose kind has a reader, and of no other.**
///
/// A material lists its texture, a module the module it imports, a file of a
/// kind registered with a reader the paths it names; a texture and a module
/// importing nothing list none.
#[test]
fn the_index_reads_dependencies_only_of_a_kind_with_a_reader() {
    let dir = tempfile::tempdir().expect("an assets folder");
    let root = dir.path();
    let texture = AssetUUID::new_v5("textures/base.png");
    let damage = AssetUUID::new_v5("scripts/combat/damage.erg");
    write(root, "textures/base.png", b"PNG");
    write(
        root,
        "materials/wood.kmat",
        &kmat(&StandardMaterial {
            base_color_texture: Some(texture),
            ..Default::default()
        }),
    );
    write(root, "scripts/combat/damage.erg", b"fn void Hit() { }");
    write(
        root,
        "scripts/ai/guard.erg",
        br#"import "combat/damage.erg"; fn void Main() { }"#,
    );
    write(
        root,
        "lists/level.kdeplist",
        b"textures/base.png\nscripts/combat/damage.erg\n",
    );

    let metadata = IndexBuilder::new(khora_io::trust::FileGuard::new(
        root,
        khora_io::trust::Trust::Project,
        khora_io::trust::Refusals::detached(),
    ))
    .build_metadata()
    .expect("the project is indexed");

    assert_eq!(dependencies_of(&metadata, "materials/wood.kmat"), [texture]);
    assert_eq!(dependencies_of(&metadata, "scripts/ai/guard.erg"), [damage]);
    assert!(dependencies_of(&metadata, "textures/base.png").is_empty());
    assert!(dependencies_of(&metadata, "scripts/combat/damage.erg").is_empty());
    let mut listed = vec![texture, damage];
    listed.sort();
    assert_eq!(
        dependencies_of(&metadata, "lists/level.kdeplist"),
        listed,
        "a kind registered with a reader is read through it"
    );
}
