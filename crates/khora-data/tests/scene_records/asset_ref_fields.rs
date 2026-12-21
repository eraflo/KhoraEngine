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

//! A derived component whose fields hold asset references: every form of
//! them goes through each encoding, a snapshot and the inspector's JSON, and
//! comes back unchanged with nothing adapted.

use khora_core::asset::{
    AssetUUID, InlineMaterial, Material, ProceduralMesh, ProceduralMeshKind, StandardMaterial,
};
use khora_core::math::LinearRgba;
use khora_core::renderer::api::gpu_scene::Mesh;
use khora_core::renderer::api::resource::CpuTexture;
use khora_data::ecs::{AssetRef, Transform};
use khora_data::scene::record::{ReportKind, VariantPayload};
use khora_data::scene::registration_of;
use khora_macros::Component;

use super::snapshot::{load_snapshot, snapshot_of};
use super::*;

/// What a character wears: a mesh, a material if any, the icons it shows.
#[derive(Debug, Clone, Component)]
#[component(domain = Render)]
pub(super) struct Outfit {
    mesh: AssetRef<Mesh>,
    material: Option<AssetRef<Box<dyn Material>>>,
    icons: Vec<AssetRef<CpuTexture>>,
}

impl Default for Outfit {
    fn default() -> Self {
        Self {
            mesh: AssetRef::Local(ProceduralMesh::unit_cube()),
            material: None,
            icons: Vec::new(),
        }
    }
}

/// The materials a painter offers, listed.
#[derive(Debug, Clone, Default, Component)]
#[component(domain = Render)]
pub(super) struct Palette {
    swatches: Vec<AssetRef<Box<dyn Material>>>,
}

/// An inline material naming a texture, so its record holds an asset reference.
fn inline_material() -> AssetRef<Box<dyn Material>> {
    AssetRef::Local(InlineMaterial::new(Box::new(StandardMaterial {
        base_color: LinearRgba::new(0.8, 0.1, 0.1, 1.0),
        base_color_texture: Some(AssetUUID::new_v5("textures/wall.png")),
        roughness: 0.6,
        ..StandardMaterial::default()
    })))
}

/// Outfits holding every saved form: a project asset, a local source, none.
fn outfits() -> Vec<Outfit> {
    vec![
        Outfit {
            mesh: AssetRef::Asset(AssetUUID::new_v5("meshes/coat.gltf")),
            material: Some(AssetRef::Asset(AssetUUID::new_v5("materials/coat.kmat"))),
            icons: vec![
                AssetRef::Asset(AssetUUID::new_v5("textures/coat.png")),
                AssetRef::Asset(AssetUUID::new_v5("textures/coat_small.png")),
            ],
        },
        Outfit {
            mesh: AssetRef::Local(ProceduralMesh::new(
                ProceduralMeshKind::Sphere,
                [0.5, 16.0, 8.0, 0.0],
            )),
            material: Some(inline_material()),
            icons: Vec::new(),
        },
        Outfit::default(),
    ]
}

/// A world holding one authored entity per outfit, in order.
fn world_of(outfits: &[Outfit]) -> (World, Vec<EntityId>) {
    let mut world = World::new();
    let entities = outfits
        .iter()
        .map(|outfit| {
            let entity = world.spawn((Transform::identity(), outfit.clone()));
            world.mark_authored(entity).expect("authored");
            entity
        })
        .collect();
    (world, entities)
}

/// The uuids `outfit` names, field by field, in order.
fn named(outfit: &Outfit) -> (AssetUUID, Option<AssetUUID>, Vec<AssetUUID>) {
    (
        outfit.mesh.uuid(),
        outfit.material.as_ref().map(AssetRef::uuid),
        outfit.icons.iter().map(AssetRef::uuid).collect(),
    )
}

/// Checks that `dst` holds, for each of `entities` of `src`, an outfit naming the same assets.
fn assert_same_outfits(src: &World, dst: &World, entities: &[EntityId], case: &str) {
    for &entity in entities {
        let id = src.persistent_id(entity).expect("an id");
        let twin = dst
            .iter_entities()
            .find(|&twin| dst.persistent_id(twin) == Some(id))
            .unwrap_or_else(|| panic!("{case}: {entity:?} has no twin"));
        let (before, after) = (
            src.clone_component::<Outfit>(entity).expect("an outfit"),
            dst.clone_component::<Outfit>(twin)
                .unwrap_or_else(|| panic!("{case}: the outfit of {entity:?} was lost")),
        );
        assert_eq!(named(&after), named(&before), "{case}: {entity:?}");
        assert_eq!(after.mesh, before.mesh, "{case}: the mesh of {entity:?}");
    }
}

/// The first inline material `record` holds, at any depth, to change it.
fn inline_material_in(record: &mut Record) -> Option<&mut Vec<(String, Record)>> {
    match record {
        Record::Variant {
            variant,
            payload: VariantPayload::Struct(fields),
            ..
        } if variant == "Inline" => fields
            .iter_mut()
            .find_map(|(name, value)| (name == "material").then_some(value))
            .and_then(|material| match material {
                Record::Struct { fields, .. } => Some(fields),
                _ => None,
            }),
        Record::Some(inner) => inline_material_in(inner),
        Record::Seq(items) => items.iter_mut().find_map(inline_material_in),
        Record::Struct { fields, .. } => fields
            .iter_mut()
            .find_map(|(_, value)| inline_material_in(value)),
        Record::Newtype { value, .. } => inline_material_in(value),
        _ => None,
    }
}

/// The record of the field `field` of `outfit`'s record, to change it.
fn field_mut<'a>(outfit: &'a mut Record, field: &str) -> &'a mut Record {
    match outfit {
        Record::Struct { fields, .. } => fields
            .iter_mut()
            .find_map(|(name, value)| (name == field).then_some(value))
            .unwrap_or_else(|| panic!("an outfit records `{field}`")),
        other => panic!("an outfit is recorded field by field, got {other:?}"),
    }
}

/// Every saved form of a reference field round-trips through each encoding,
/// nothing adapted.
#[test]
fn reference_fields_round_trip_through_each_encoding() {
    let (src, entities) = world_of(&outfits());
    for (name, encoding) in every_encoding() {
        let (dst, applied) = reload(&src, name, encoding);
        assert!(
            applied.report.is_clean(),
            "{name}: a same-version round trip adapted something: {:?}",
            applied.report.entries
        );
        assert_same_outfits(&src, &dst, &entities, name);
    }
}

/// Every form of a reference field, a value made in code included, goes
/// through a snapshot and back; the component's snapshot schema is complete.
#[test]
fn reference_fields_round_trip_through_a_snapshot() {
    let outfit = registration_of("Outfit").expect("`Outfit` is registered");
    assert!(
        (outfit.traced)().summary.complete,
        "`Outfit` has an incomplete snapshot schema"
    );

    let mut forms = outfits();
    forms.push(Outfit {
        mesh: AssetRef::Made(AssetUUID::new()),
        material: Some(AssetRef::Made(AssetUUID::new())),
        icons: vec![AssetRef::Made(AssetUUID::new())],
    });
    let (src, entities) = world_of(&forms);
    let file = snapshot_of(&src);
    let mut dst = World::new();
    let applied =
        load_snapshot(&mut dst, &file).unwrap_or_else(|e| panic!("the snapshot did not load: {e}"));

    assert!(
        applied.report.is_clean(),
        "a snapshot adapted something: {:?}",
        applied.report.entries
    );
    assert_same_outfits(&src, &dst, &entities, "snapshot");
}

/// The inspector's JSON of an outfit reads back into the same outfit, each
/// reference field in its one-key form.
#[test]
fn reference_fields_round_trip_through_the_inspector_json() {
    let outfit = registration_of("Outfit").expect("`Outfit` is registered");
    let (src, entities) = world_of(&outfits());
    let mut dst = World::new();
    for &entity in &entities {
        let json = (outfit.to_json)(&src, entity).expect("an outfit has a JSON form");
        assert!(
            json["mesh"].as_object().is_some_and(|form| form.len() == 1),
            "a reference field is one key, its form: {json}"
        );
        let target = dst.spawn(Transform::identity());
        (outfit.from_json)(&mut dst, target, &json)
            .unwrap_or_else(|e| panic!("an outfit does not read its own JSON {json}: {e}"));
        assert_eq!((outfit.to_json)(&dst, target), Some(json.clone()));
        assert_eq!(
            dst.clone_component::<Outfit>(target)
                .map(|outfit| named(&outfit)),
            src.clone_component::<Outfit>(entity)
                .map(|outfit| named(&outfit)),
            "{json}"
        );
    }
}

/// What a load adapts inside a field's inline material is reported at the
/// field's path, as it is for the component `AssetRef`, never swallowed.
#[test]
fn a_damaged_inline_material_in_a_field_is_reported_at_its_path() {
    let outfit = Outfit {
        material: Some(inline_material()),
        ..Outfit::default()
    };
    let (src, entities) = world_of(&[outfit]);
    let id = src.persistent_id(entities[0]).expect("an id");
    let mut record = capture_world(&src).expect("captures");

    // An older material, without `specular`, and a newer one's `sparkle`.
    let material =
        inline_material_in(value_mut(&mut record, id, "Outfit")).expect("an inline material");
    let before = material.len();
    material.retain(|(name, _)| name != "specular");
    assert_eq!(material.len(), before - 1, "the material saves `specular`");
    material.push(("sparkle".to_owned(), Record::F32(0.5)));

    let mut dst = World::new();
    let applied = apply(&mut dst, &record, Identity::Keep).expect("the record loads");

    for (leaf, kind) in [
        ("Inline.material.specular", ReportKind::Defaulted),
        ("Inline.material.sparkle", ReportKind::Dropped),
    ] {
        assert!(
            applied.report.entries.iter().any(|entry| {
                entry.entity == Some(id)
                    && entry.component.as_deref() == Some("Outfit")
                    && entry.path.starts_with("material")
                    && entry.path.ends_with(leaf)
                    && entry.kind == kind
            }),
            "`material…{leaf}` is not reported {kind:?}: {:?}",
            applied.report.entries
        );
    }
}

/// A field naming a form its kind does not have, or no form at all, fails
/// the load whole; the world is left as it was.
#[test]
fn a_reference_field_with_no_form_of_its_kind_fails_the_load() {
    let (src, entities) = world_of(&[Outfit::default()]);
    let id = src.persistent_id(entities[0]).expect("an id");
    let captured = capture_world(&src).expect("captures");

    let no_such_form = {
        let mut record = captured.clone();
        match field_mut(value_mut(&mut record, id, "Outfit"), "mesh") {
            Record::Variant { variant, .. } => *variant = "Inline".to_owned(),
            other => panic!("a mesh field is recorded as its form, got {other:?}"),
        }
        record
    };
    let no_form = {
        let mut record = captured.clone();
        *field_mut(value_mut(&mut record, id, "Outfit"), "mesh") = Record::U64(3);
        record
    };
    for (case, record) in [("no such form", no_such_form), ("no form", no_form)] {
        let mut dst = World::new();
        assert!(
            apply(&mut dst, &record, Identity::Keep).is_err(),
            "{case}: the load went through"
        );
        assert_eq!(dst.iter_entities().count(), 0, "{case}: the load added");
    }
}

/// A field naming a value made in code reads back from the inspector's JSON,
/// one key, `Made`.
#[test]
fn a_made_reference_field_round_trips_through_the_inspector_json() {
    let outfit = registration_of("Outfit").expect("`Outfit` is registered");
    let made = Outfit {
        mesh: AssetRef::Made(AssetUUID::new()),
        material: Some(AssetRef::Made(AssetUUID::new())),
        icons: vec![AssetRef::Made(AssetUUID::new())],
    };
    let (src, entities) = world_of(std::slice::from_ref(&made));
    let json = (outfit.to_json)(&src, entities[0]).expect("an outfit has a JSON form");
    assert!(json["mesh"].get("Made").is_some(), "{json}");

    let mut dst = World::new();
    let target = dst.spawn(Transform::identity());
    (outfit.from_json)(&mut dst, target, &json)
        .unwrap_or_else(|e| panic!("an outfit does not read its own JSON {json}: {e}"));
    assert_eq!(
        dst.clone_component::<Outfit>(target)
            .map(|back| named(&back)),
        Some(named(&made)),
        "{json}"
    );
}

/// A field naming a value made in code, written into a scene record (by hand:
/// no save writes one), is dropped with its component on load and reported
/// `Dropped`; the entity keeps its other components.
#[test]
fn a_made_reference_field_read_from_a_file_is_dropped() {
    let (src, entities) = world_of(&outfits()[..1]);
    let id = src.persistent_id(entities[0]).expect("an id");
    let mut record = capture_world(&src).expect("captures");
    match field_mut(value_mut(&mut record, id, "Outfit"), "mesh") {
        Record::Variant { variant, .. } => *variant = "Made".to_owned(),
        other => panic!("a mesh field is recorded as its form, got {other:?}"),
    }

    let mut dst = World::new();
    let applied = apply(&mut dst, &record, Identity::Keep).expect("the record loads");

    let loaded = dst.entity_with_id(id).expect("the entity loads");
    assert!(
        dst.get::<Outfit>(loaded).is_none(),
        "an outfit naming a value made in code was read from a file"
    );
    assert!(
        dst.get::<Transform>(loaded).is_some(),
        "the entity lost its transform"
    );
    assert!(
        applied.report.entries.iter().any(|entry| {
            entry.entity == Some(id)
                && entry.component.as_deref() == Some("Outfit")
                && entry.kind == ReportKind::Dropped
        }),
        "the outfit dropped is not reported: {:?}",
        applied.report.entries
    );
}

/// What a load adapts inside an inline material listed in a field is
/// reported at that item's index.
#[test]
fn a_damaged_inline_material_in_a_list_field_is_reported_at_its_index() {
    let mut world = World::new();
    let painter = world.spawn((
        Transform::identity(),
        Palette {
            swatches: vec![
                AssetRef::Asset(AssetUUID::new_v5("materials/wall.kmat")),
                inline_material(),
            ],
        },
    ));
    let id = world.mark_authored(painter).expect("authored");
    let mut record = capture_world(&world).expect("captures");

    let material =
        inline_material_in(value_mut(&mut record, id, "Palette")).expect("an inline material");
    material.retain(|(name, _)| name != "specular");

    let mut dst = World::new();
    let applied = apply(&mut dst, &record, Identity::Keep).expect("the record loads");

    assert!(
        applied
            .report
            .entries
            .contains(&khora_data::scene::record::ReportEntry {
                entity: Some(id),
                component: Some("Palette".to_owned()),
                path: "swatches[1].Inline.material.specular".to_owned(),
                kind: ReportKind::Defaulted,
            }),
        "`swatches[1]…specular` is not reported at its index: {:?}",
        applied.report.entries
    );
}

/// Copying an entity within the session keeps a field naming a value made in
/// code, as a copy of a reference component does.
#[test]
fn copying_an_entity_keeps_a_made_reference_field() {
    let made = Outfit {
        mesh: AssetRef::Made(AssetUUID::new()),
        material: Some(AssetRef::Made(AssetUUID::new())),
        icons: vec![AssetRef::Made(AssetUUID::new())],
    };
    let (mut world, entities) = world_of(std::slice::from_ref(&made));

    let (copy, report) =
        khora_data::scene::copy_subtree(&mut world, entities[0], &khora_data::scene::NoPrefabs)
            .expect("the entity copies");

    assert_eq!(
        world
            .clone_component::<Outfit>(copy)
            .map(|outfit| named(&outfit)),
        Some(named(&made)),
        "the copy lost its outfit; the copy reported {:?}",
        report.entries
    );
    assert!(report.is_clean(), "the copy reported {:?}", report.entries);
}
