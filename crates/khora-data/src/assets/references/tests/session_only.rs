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

//! Values made in code: never written to a scene, dropped from a file.

use super::*;

/// A component holding a value made in code, in any of its fields, is left
/// out of a scene and reported not saved.
#[test]
fn a_component_holding_a_made_reference_is_session_only() {
    let mut world = world();
    let made_mesh = world.spawn((
        Transform::identity(),
        Loadout {
            mesh: AssetRef::Made(AssetUUID::new()),
            ..Loadout::default()
        },
    ));
    let made_font = world.spawn((
        Transform::identity(),
        Loadout {
            fonts: vec![
                AssetRef::Asset(AssetUUID::new_v5("fonts/title.ttf")),
                AssetRef::Made(AssetUUID::new()),
            ],
            ..Loadout::default()
        },
    ));
    let made_mesh = world.mark_authored(made_mesh).expect("authored");
    let made_font = world.mark_authored(made_font).expect("authored");

    let (record, left_out) = capture_world_reporting(&world).expect("captures");

    assert!(
        !record
            .pages
            .iter()
            .any(|page| page.components.iter().any(|name| name == "Loadout")),
        "a loadout naming a value made in code is recorded"
    );
    let not_saved = |entity| ReportEntry {
        entity: Some(entity),
        component: Some("Loadout".to_owned()),
        path: String::new(),
        kind: ReportKind::NotSaved,
    };
    assert_eq!(left_out.len(), 2, "{left_out:?}");
    assert!(left_out.contains(&not_saved(made_mesh)), "{left_out:?}");
    assert!(left_out.contains(&not_saved(made_font)), "{left_out:?}");
}

/// A value made in code held inside a struct of a field is never written to
/// a scene: the component is left out and reported not saved.
#[test]
fn a_made_reference_inside_a_struct_field_is_not_saved() {
    let mut world = World::new();
    world.register_component::<Kit>(SemanticDomain::Render);
    let entity = world.spawn((
        Transform::identity(),
        Kit {
            slots: vec![Slot {
                mesh: AssetRef::Made(AssetUUID::new()),
            }],
        },
    ));
    let id = world.mark_authored(entity).expect("authored");

    let (record, left_out) = capture_world_reporting(&world).expect("captures");

    assert!(
        !record
            .pages
            .iter()
            .any(|page| page.components.iter().any(|name| name == "Kit")),
        "a kit naming a value made in code is recorded"
    );
    assert!(
        left_out.contains(&ReportEntry {
            entity: Some(id),
            component: Some("Kit".to_owned()),
            path: String::new(),
            kind: ReportKind::NotSaved,
        }),
        "{left_out:?}"
    );
}

/// A skipped field's reference is not listed, as it is not saved, and a value
/// made in code there never keeps its component out of a scene; one in a
/// saved field does.
#[test]
fn a_skipped_reference_field_is_neither_listed_nor_session_only() {
    let rock = AssetUUID::new_v5("meshes/rock.gltf");
    let made = AssetUUID::new();
    let cached = Preview {
        shown: AssetRef::Asset(rock),
        cached: Some(AssetRef::Made(made)),
    };
    assert_eq!(listed(&cached), HashSet::from([named(rock, kinds::MESH)]));
    assert!(component_scan(ComponentKey::of::<Preview>()).is_some());

    let mut world = World::new();
    world.register_component::<Preview>(SemanticDomain::Render);
    let kept = world.spawn((Transform::identity(), cached));
    let kept = world.mark_authored(kept).expect("authored");
    let shown_made = world.spawn((
        Transform::identity(),
        Preview {
            shown: AssetRef::Made(AssetUUID::new()),
            cached: None,
        },
    ));
    let shown_made = world.mark_authored(shown_made).expect("authored");

    let (record, left_out) = capture_world_reporting(&world).expect("captures");

    let saved: Vec<_> = record
        .pages
        .iter()
        .filter(|page| page.components.iter().any(|name| name == "Preview"))
        .flat_map(|page| page.rows.iter().copied())
        .collect();
    assert_eq!(saved, vec![kept], "{left_out:?}");
    assert_eq!(
        left_out,
        vec![ReportEntry {
            entity: Some(shown_made),
            component: Some("Preview".to_owned()),
            path: String::new(),
            kind: ReportKind::NotSaved,
        }]
    );
}

/// A value made in code inside an enum field of a shape the boot accepts,
/// written into a scene record by hand, is dropped with its component on load.
#[test]
fn a_made_reference_in_an_enum_field_read_from_a_file_is_dropped() {
    let hand = Hand {
        grip: Grip::Held(AssetRef::Asset(AssetUUID::new_v5("meshes/sword.gltf"))),
    };
    let (record, id) = made_by_hand(hand, "Hand");
    assert_dropped::<Hand>(&record, id, "Hand");
}
