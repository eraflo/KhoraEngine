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

//! Where a registered component's saved form holds its asset references:
//! the path from its root to each, and the kind each names.

use khora_core::asset::font::Font;
use khora_core::asset::kinds;
use khora_macros::Component;

use super::*;
use crate::ecs::AssetRef;
use crate::scene::registration_of;

/// The faces a placard is lettered in, some slots left empty.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct Placard {
    faces: Vec<Option<AssetRef<Font>>>,
}

/// A signpost, its references inside a struct field of its own.
#[derive(Debug, Clone, Default, Component)]
struct Signpost {
    placard: Placard,
}

/// The paths the registration of the component `name` lists.
fn paths_of(name: &str) -> &'static [AssetPath] {
    let registration = registration_of(name).unwrap_or_else(|| panic!("`{name}` is registered"));
    (registration.traced)().asset_paths.as_slice()
}

/// The path `steps`, naming an asset of `kind`.
fn path(steps: &[AssetStep], kind: khora_core::asset::AssetKind) -> AssetPath {
    AssetPath {
        steps: steps.to_vec(),
        kind,
    }
}

/// **A component lists where its references sit**: a field's optional
/// reference by the field then the option, a component that is a reference
/// by its root, and a component holding none by nothing.
#[test]
fn a_component_lists_where_its_references_sit() {
    assert_eq!(
        paths_of("UiImage"),
        [path(
            &[AssetStep::Field("texture"), AssetStep::Some],
            kinds::TEXTURE
        )],
        "a UI image names its texture, through the option"
    );
    assert_eq!(
        paths_of("AssetRef<Mesh>"),
        [path(&[], kinds::MESH)],
        "a mesh reference is a reference at its root"
    );
    assert_eq!(
        paths_of("AssetRef<Box<dyn Material>>"),
        [path(&[], kinds::MATERIAL)],
        "a material reference is a reference at its root"
    );
    assert!(
        paths_of("Transform").is_empty(),
        "a transform holds no reference: {:?}",
        paths_of("Transform")
    );
}

/// The other built-in components holding a reference list it as the UI
/// image does: a source's sound, a text's font.
#[test]
fn a_sound_and_a_font_field_list_their_paths() {
    assert_eq!(
        paths_of("AudioSource"),
        [path(
            &[AssetStep::Field("sound"), AssetStep::Some],
            kinds::SOUND
        )]
    );
    assert_eq!(
        paths_of("UiText"),
        [path(
            &[AssetStep::Field("font"), AssetStep::Some],
            kinds::FONT
        )]
    );
}

/// **A reference at depth is found**: inside a struct field, an item of a
/// list, the value of an option.
#[test]
fn nested_references_are_found() {
    assert_eq!(
        paths_of("Signpost"),
        [path(
            &[
                AssetStep::Field("placard"),
                AssetStep::Field("faces"),
                AssetStep::Item,
                AssetStep::Some,
            ],
            kinds::FONT
        )]
    );
}

/// What a type's trace says lists the same paths the registration does: the
/// registration reads them from it.
#[test]
fn a_types_trace_lists_its_reference_paths() {
    let cell = std::sync::OnceLock::new();
    let traced = traced_once::<Placard>(&cell, "Placard", &[]);
    assert_eq!(
        traced.asset_paths,
        [path(
            &[AssetStep::Field("faces"), AssetStep::Item, AssetStep::Some],
            kinds::FONT
        )]
    );
}
