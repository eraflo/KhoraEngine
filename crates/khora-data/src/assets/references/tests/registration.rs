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

//! Which components hold asset references, and are registered as holders.

use super::*;

/// A derived component names every reference of its fields, bare, optional
/// or listed: a local source by its content, a made value by its uuid.
#[test]
fn a_derived_component_lists_its_reference_fields() {
    let sphere = ProceduralMesh::new(ProceduralMeshKind::Sphere, [0.5, 16.0, 16.0, 0.0]);
    let icon = AssetUUID::new_v5("textures/icon.png");
    let title = AssetUUID::new_v5("fonts/title.ttf");
    let made = AssetUUID::new();
    let full = Loadout {
        mesh: AssetRef::Local(sphere.clone()),
        icon: Some(AssetRef::Asset(icon)),
        fonts: vec![AssetRef::Asset(title), AssetRef::Made(made)],
    };

    let mut out = Vec::new();
    full.references(&mut out);
    assert_eq!(out.len(), 4, "one entry per reference: {out:?}");
    assert_eq!(
        out.into_iter().collect::<HashSet<_>>(),
        HashSet::from([
            local(LocalSource::<Mesh>::uuid(&sphere), kinds::MESH),
            named(icon, kinds::TEXTURE),
            named(title, kinds::FONT),
            super::made(made, kinds::FONT),
        ])
    );

    let rock = AssetUUID::new_v5("meshes/rock.gltf");
    let bare = Loadout {
        mesh: AssetRef::Asset(rock),
        icon: None,
        fonts: Vec::new(),
    };
    assert_eq!(
        listed(&bare),
        HashSet::from([named(rock, kinds::MESH)]),
        "an empty option and an empty list name nothing"
    );
}

/// A derived component with a reference field is registered, and its scan
/// reads every row of it in a world, and nothing else.
#[test]
fn a_component_with_references_is_registered() {
    let scan = component_scan(ComponentKey::of::<Loadout>())
        .expect("`Loadout` holds references: it is registered");

    let mut world = world();
    let rock = AssetUUID::new_v5("meshes/rock.gltf");
    let icon = AssetUUID::new_v5("textures/icon.png");
    let title = AssetUUID::new_v5("fonts/title.ttf");
    world.spawn((
        Transform::identity(),
        Loadout {
            mesh: AssetRef::Asset(rock),
            icon: Some(AssetRef::Asset(icon)),
            fonts: Vec::new(),
        },
    ));
    world.spawn((
        Transform::identity(),
        Loadout {
            mesh: AssetRef::Asset(rock),
            icon: None,
            fonts: vec![AssetRef::Asset(title)],
        },
    ));
    world.spawn((Transform::identity(), Name::new("No loadout")));

    assert_eq!(
        scanned(scan, &world),
        HashSet::from([
            named(rock, kinds::MESH),
            named(icon, kinds::TEXTURE),
            named(title, kinds::FONT),
        ])
    );
    assert!(
        scanned(scan, &World::new()).is_empty(),
        "a world with no row of it names nothing"
    );
}

/// A reference that is itself a component is registered, and its scan reads
/// every row of it.
#[test]
fn an_asset_ref_component_is_registered() {
    let scan = component_scan(ComponentKey::of::<AssetRef<Mesh>>())
        .expect("`AssetRef<Mesh>` is registered");
    assert!(
        component_scan(ComponentKey::of::<AssetRef<Box<dyn Material>>>()).is_some(),
        "`AssetRef<Box<dyn Material>>` is registered"
    );

    let mut world = World::new();
    let rock = AssetUUID::new_v5("meshes/rock.gltf");
    world.spawn((Transform::identity(), AssetRef::<Mesh>::Asset(rock)));
    world.spawn((
        Transform::identity(),
        AssetRef::<Mesh>::Local(ProceduralMesh::unit_cube()),
    ));

    assert_eq!(
        scanned(scan, &world),
        HashSet::from([
            named(rock, kinds::MESH),
            local(
                LocalSource::<Mesh>::uuid(&ProceduralMesh::unit_cube()),
                kinds::MESH
            ),
        ])
    );
}

/// A component with no reference field is no holder: only a holder of
/// references is scanned.
#[test]
fn a_component_without_references_is_no_holder() {
    assert!(
        component_scan(ComponentKey::of::<Loadout>()).is_some(),
        "the registrations are collected: `Loadout` holds references"
    );
    for (name, key) in [
        ("Transform", ComponentKey::of::<Transform>()),
        ("Name", ComponentKey::of::<Name>()),
    ] {
        assert!(
            component_scan(key).is_none(),
            "`{name}` holds no reference but is a holder"
        );
    }
}

/// The engine's text, image and audio source components hold references:
/// each is registered, and its scan names the asset its row names.
#[test]
fn the_text_image_and_audio_source_name_their_assets() {
    use crate::ecs::AudioSource;
    use crate::ui::{UiImage, UiText};

    let font = AssetUUID::new_v5("fonts/body.ttf");
    let icon = AssetUUID::new_v5("ui/icon.png");
    let bell = AssetUUID::new_v5("sounds/bell.wav");
    let mut world = World::new();
    world.spawn(UiText {
        font: Some(AssetRef::Asset(font)),
        ..UiText::default()
    });
    world.spawn(UiImage {
        texture: Some(AssetRef::Asset(icon)),
    });
    world.spawn(AudioSource::new(AssetRef::Asset(bell)));

    for (key, expected) in [
        (ComponentKey::of::<UiText>(), named(font, kinds::FONT)),
        (ComponentKey::of::<UiImage>(), named(icon, kinds::TEXTURE)),
        (ComponentKey::of::<AudioSource>(), named(bell, kinds::SOUND)),
    ] {
        let scan = component_scan(key)
            .unwrap_or_else(|| panic!("{key:?} holds references: it is registered"));
        assert_eq!(scanned(scan, &world), HashSet::from([expected]), "{key:?}");
        assert!(world.is_observed(key), "{key:?} is observed by the world");
    }
}

/// An image naming no texture names nothing: a default `UiImage`, as
/// "+ Add Component" makes it, lists no reference, and a world holding one
/// gives the resolver nothing to ask for.
#[test]
fn a_ui_image_without_texture_names_nothing() {
    use crate::ui::UiImage;

    assert_eq!(UiImage::default().texture, None);
    assert_eq!(listed(&UiImage::default()), HashSet::new());

    let mut world = World::new();
    world.spawn(UiImage::default());
    let scan = component_scan(ComponentKey::of::<UiImage>()).expect("`UiImage` holds references");
    assert_eq!(scanned(scan, &world), HashSet::new());
}
