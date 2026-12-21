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

//! References held in containers, trees, tuples and enums are listed.

use super::*;

/// A reference held in any container a saved field can be (an array, a box,
/// a tuple, a map) is listed, and its component is a registered holder, as
/// its saved form names the asset.
#[test]
fn a_reference_in_any_saved_container_is_listed() {
    let mesh = |path: &str| AssetUUID::new_v5(path);
    let wardrobe = Wardrobe {
        hooks: [
            AssetRef::Asset(mesh("meshes/coat.gltf")),
            AssetRef::Asset(mesh("meshes/hat.gltf")),
        ],
        spare: Box::new(AssetRef::Asset(mesh("meshes/scarf.gltf"))),
        scaled: (AssetRef::Asset(mesh("meshes/boot.gltf")), 2.0),
        by_name: [(
            "cloak".to_owned(),
            AssetRef::Asset(mesh("meshes/cloak.gltf")),
        )]
        .into_iter()
        .collect(),
    };
    let names_assets = crate::scene::registration_of("Wardrobe")
        .map(|reg| (reg.traced)().names_assets)
        .expect("`Wardrobe` is registered");
    assert!(names_assets, "the saved form of `Wardrobe` names meshes");

    assert_eq!(
        listed(&wardrobe),
        [
            "meshes/coat.gltf",
            "meshes/hat.gltf",
            "meshes/scarf.gltf",
            "meshes/boot.gltf",
            "meshes/cloak.gltf",
        ]
        .into_iter()
        .map(|path| named(mesh(path), kinds::MESH))
        .collect::<HashSet<_>>()
    );
    assert!(
        component_scan(ComponentKey::of::<Wardrobe>()).is_some(),
        "`Wardrobe` names assets but is no registered holder"
    );
}

/// A component holding a tree of a struct that holds itself lists what every
/// line of the tree names, is a registered holder, and its saved form names
/// assets.
#[test]
fn a_component_holding_a_recursive_struct_lists_its_whole_tree() {
    let asked = AssetUUID::new_v5("meshes/asked.gltf");
    let answer = AssetUUID::new_v5("meshes/answer.gltf");
    let dialogue = Dialogue {
        lines: vec![Line {
            shown: Some(AssetRef::Asset(asked)),
            replies: vec![
                Line {
                    shown: Some(AssetRef::Asset(answer)),
                    replies: Vec::new(),
                },
                Line {
                    shown: None,
                    replies: Vec::new(),
                },
            ],
        }],
    };

    assert_eq!(
        listed(&dialogue),
        HashSet::from([named(asked, kinds::MESH), named(answer, kinds::MESH)])
    );
    assert!(
        component_scan(ComponentKey::of::<Dialogue>()).is_some(),
        "`Dialogue` names assets but is no registered holder"
    );
    let names_assets = crate::scene::registration_of("Dialogue")
        .map(|reg| (reg.traced)().names_assets)
        .expect("`Dialogue` is registered");
    assert!(names_assets, "the saved form of `Dialogue` names meshes");
}

/// A reference paired in a tuple with a value of a type the listing does not
/// know (a duration) is listed, as its saved form names it.
#[test]
fn a_reference_paired_with_any_value_is_listed() {
    let shown = AssetUUID::new_v5("meshes/shown.gltf");
    let timed = AssetUUID::new_v5("meshes/timed.gltf");
    let cue = Cue {
        shown: AssetRef::Asset(shown),
        timed: (AssetRef::Asset(timed), std::time::Duration::from_secs(2)),
    };

    assert_eq!(
        listed(&cue),
        HashSet::from([named(shown, kinds::MESH), named(timed, kinds::MESH)])
    );
}

/// A reference inside an enum of the user's, held by a component, is listed,
/// and the component is a registered holder.
#[test]
fn a_reference_inside_an_enum_field_is_listed() {
    let held = AssetUUID::new_v5("meshes/sword.gltf");
    let hand = Hand {
        grip: Grip::Held(AssetRef::Asset(held)),
    };

    assert_eq!(listed(&hand), HashSet::from([named(held, kinds::MESH)]));
    assert!(
        component_scan(ComponentKey::of::<Hand>()).is_some(),
        "`Hand` names assets but is no registered holder"
    );
}

/// A reference in a copy-on-write list, which a save writes as a list, is listed.
#[test]
fn a_reference_in_a_copy_on_write_list_is_listed() {
    let hook = AssetUUID::new_v5("meshes/hook.gltf");
    let rack = Rack {
        meshes: std::borrow::Cow::Owned(vec![AssetRef::Asset(hook)]),
    };

    assert_eq!(listed(&rack), HashSet::from([named(hook, kinds::MESH)]));
}
