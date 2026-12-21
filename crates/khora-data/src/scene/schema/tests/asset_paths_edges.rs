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

//! Where a component's references sit when its fields are renamed, held in a
//! map, in a type holding itself, or in an enum's variant.

use std::collections::BTreeMap;

use khora_core::asset::font::Font;
use khora_core::asset::{kinds, AssetKind};
use khora_macros::Component;

use super::*;
use crate::ecs::AssetRef;
use crate::scene::registration_of;

/// A caption whose size was once named otherwise, beside its font.
#[derive(Debug, Clone, Default, Component)]
struct Caption {
    #[component(formerly = "point_size")]
    size: f32,
    font: Option<AssetRef<Font>>,
}

/// A caption whose font itself was once named otherwise.
#[derive(Debug, Clone, Default, Component)]
struct Heading {
    #[component(formerly = "face")]
    font: Option<AssetRef<Font>>,
    size: f32,
}

/// The fonts a ticker shows, by their language.
#[derive(Debug, Clone, Default, Component)]
struct Ticker {
    fonts: BTreeMap<String, AssetRef<Font>>,
}

/// One heading of an outline, and those under it.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct Outline {
    font: Option<AssetRef<Font>>,
    children: Vec<Outline>,
}

/// A document whose outline holds itself.
#[derive(Debug, Clone, Default, Component)]
struct Document {
    outline: Outline,
}

/// The face of a sign: none, or a font.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
enum Face {
    #[default]
    Plain,
    Lettered(AssetRef<Font>),
}

/// A sign whose font sits in an enum's variant.
#[derive(Debug, Clone, Default, Component)]
struct Lettering {
    face: Face,
}

/// The paths the registration of the component `name` lists.
fn paths_of(name: &str) -> &'static [AssetPath] {
    let registration = registration_of(name).unwrap_or_else(|| panic!("`{name}` is registered"));
    (registration.traced)().asset_paths.as_slice()
}

/// The path `steps`, naming an asset of `kind`.
fn path(steps: &[AssetStep], kind: AssetKind) -> AssetPath {
    AssetPath {
        steps: steps.to_vec(),
        kind,
    }
}

/// A field read under an older name too still names its sibling's reference
/// by the sibling's own name.
#[test]
fn a_renamed_field_beside_a_reference_keeps_its_path() {
    assert_eq!(
        paths_of("Caption"),
        [path(
            &[AssetStep::Field("font"), AssetStep::Some],
            kinds::FONT
        )]
    );
}

/// A reference read under an older name too is named by its current one.
#[test]
fn a_renamed_reference_is_named_by_its_current_name() {
    assert_eq!(
        paths_of("Heading"),
        [path(
            &[AssetStep::Field("font"), AssetStep::Some],
            kinds::FONT
        )]
    );
}

/// A map's references are its values.
#[test]
fn a_maps_values_are_references() {
    assert_eq!(
        paths_of("Ticker"),
        [path(
            &[AssetStep::Field("fonts"), AssetStep::Value],
            kinds::FONT
        )]
    );
}

/// A type holding itself is walked once: its own reference is listed, and
/// the walk ends.
#[test]
fn a_type_holding_itself_lists_its_reference_once() {
    assert_eq!(
        paths_of("Document"),
        [path(
            &[
                AssetStep::Field("outline"),
                AssetStep::Field("font"),
                AssetStep::Some
            ],
            kinds::FONT
        )]
    );
}

/// A reference in an enum's variant has no step to reach it: nothing is
/// listed, and the registration still answers.
#[test]
fn a_reference_in_an_enum_variant_is_not_listed() {
    assert!(
        paths_of("Lettering").is_empty(),
        "{:?}",
        paths_of("Lettering")
    );
}
