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

//! Applying an instance to its prefab when a member holds a value only the
//! session holds (a mesh made in code): no prefab file can take it.

use khora_core::asset::AssetUUID;
use khora_core::renderer::api::gpu_scene::Mesh;
use khora_data::ecs::{AssetRef, Name, Transform};
use khora_data::scene::record::{ReportEntry, ReportKind, VariantPayload};
use khora_data::scene::{
    apply_to_prefab_reporting, capture_subtree, instance_of, instantiate_prefab, PrefabApply,
    SaveError,
};
use khora_macros::Component;

use super::prefab_sample::Library;
use super::*;

/// How a member is rigged: the mesh it shows, and spare meshes beside it.
#[derive(Debug, Clone, Component)]
#[component(domain = Render)]
pub(super) struct Rigging {
    mesh: AssetRef<Mesh>,
    spares: Vec<AssetRef<Mesh>>,
}

impl Default for Rigging {
    fn default() -> Self {
        Self {
            mesh: AssetRef::Asset(AssetUUID::new_v5("meshes/lid.gltf")),
            spares: Vec::new(),
        }
    }
}

/// A crate prefab's record and its lid's id in it, and a world holding an
/// instance of it under `id` whose lid was given a mesh made in code, with
/// the lid's entity.
fn crate_with_made_lid(id: AssetUUID) -> (Library, World, EntityId) {
    let mut prefab = World::new();
    let root = prefab.spawn((Transform::identity(), Name::new("Crate")));
    let lid = prefab.spawn((
        Transform::identity(),
        Name::new("Lid"),
        AssetRef::<Mesh>::Asset(AssetUUID::new()),
    ));
    prefab.set_parent(lid, Some(root));
    prefab.mark_authored(root).expect("authored");
    let lid = prefab.mark_authored(lid).expect("authored");
    let library = Library::default().with(
        id,
        capture_subtree(&prefab, root).expect("the crate captures"),
    );

    let mut world = World::new();
    let root = instantiate_prefab(&mut world, id, &library).expect("the crate instantiates");
    let instance = world.persistent_id(root).expect("an id");
    let lid = world
        .entity_with_id(PersistentId::within(instance, lid))
        .expect("the instance's lid");
    assert!(world.set_component(lid, AssetRef::<Mesh>::Made(AssetUUID::new())));
    (library, world, lid)
}

/// Applying the whole instance reports the lid's mesh made in code `NotSaved`
/// on the lid: the prefab keeps its own mesh.
#[test]
fn apply_to_prefab_reporting_reports_a_mesh_made_in_code_it_cannot_write() {
    let id = AssetUUID::new();
    let (library, world, lid) = crate_with_made_lid(id);
    let instance = instance_of(&world, lid, &library).expect("an instance");

    let (_, left_out) =
        apply_to_prefab_reporting(&world, &instance, &PrefabApply::Instance, &library)
            .expect("the instance applies");

    assert_eq!(
        left_out,
        [ReportEntry {
            entity: world.persistent_id(lid),
            component: Some("AssetRef<Mesh>".to_owned()),
            path: String::new(),
            kind: ReportKind::NotSaved,
        }]
    );
}

/// Applying the lid's mesh alone is refused, saying why: the value lives only
/// in this session, and a prefab cannot hold it.
#[test]
fn applying_a_mesh_made_in_code_alone_is_refused_as_session_only() {
    let id = AssetUUID::new();
    let (library, world, lid) = crate_with_made_lid(id);
    let instance = instance_of(&world, lid, &library).expect("an instance");

    let refused = apply_to_prefab_reporting(
        &world,
        &instance,
        &PrefabApply::Component {
            entity: lid,
            component: "AssetRef<Mesh>".to_owned(),
        },
        &library,
    );

    match refused {
        Err(SaveError::Prefab(message)) => assert!(
            message.contains("only in this session"),
            "the refusal does not say why: {message}"
        ),
        other => panic!("applying a mesh made in code is not refused: {other:?}"),
    }
}

/// Applying one field of a member's component alone writes that field when it
/// holds an authored asset, though another field of the component holds a
/// mesh made in code: only the field applied goes into the prefab.
#[test]
fn applying_an_authored_field_beside_a_made_one_writes_it() {
    let mut prefab = World::new();
    let root = prefab.spawn((Transform::identity(), Name::new("Crate")));
    let lid = prefab.spawn((Transform::identity(), Rigging::default()));
    prefab.set_parent(lid, Some(root));
    prefab.mark_authored(root).expect("authored");
    let lid_id = prefab.mark_authored(lid).expect("authored");
    let id = AssetUUID::new();
    let library = Library::default().with(
        id,
        capture_subtree(&prefab, root).expect("the crate captures"),
    );

    let mut world = World::new();
    let root = instantiate_prefab(&mut world, id, &library).expect("the crate instantiates");
    let instance = world.persistent_id(root).expect("an id");
    let lid = world
        .entity_with_id(PersistentId::within(instance, lid_id))
        .expect("the instance's lid");
    let reshaped = AssetUUID::new_v5("meshes/lid_dented.gltf");
    assert!(world.set_component(
        lid,
        Rigging {
            mesh: AssetRef::Asset(reshaped),
            spares: vec![AssetRef::Made(AssetUUID::new())],
        },
    ));
    let instance = instance_of(&world, lid, &library).expect("an instance");

    let (applied, _) = apply_to_prefab_reporting(
        &world,
        &instance,
        &PrefabApply::Field {
            entity: lid,
            component: "Rigging".to_owned(),
            path: vec!["mesh".to_owned()],
        },
        &library,
    )
    .unwrap_or_else(|e| panic!("applying the authored `mesh` alone was refused: {e}"));

    let (page, column, row) = slot_of(&applied, lid_id, "Rigging").expect("the lid is rigged");
    let mesh = match &applied.pages[page].columns[column][row] {
        Record::Struct { fields, .. } => fields
            .iter()
            .find_map(|(name, value)| (name == "mesh").then_some(value))
            .cloned(),
        other => panic!("a rigging is recorded field by field, got {other:?}"),
    };
    assert!(
        matches!(
            &mesh,
            Some(Record::Variant { variant, payload: VariantPayload::Newtype(uuid), .. })
                if variant == "Asset" && **uuid == Record::Asset(reshaped)
        ),
        "the prefab's lid does not show the applied mesh: {mesh:?}"
    );
}
