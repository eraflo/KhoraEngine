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

//! What an asset reference names, in each of its forms, and how a field

mod asset_ref_component;
mod forms;
mod local_sources;
mod refused;

use khora_core::asset::font::Font;
use khora_core::asset::{
    AssetUUID, InlineMaterial, LocalSource, Material, ProceduralMesh, ProceduralMeshKind,
    StandardMaterial,
};
use khora_core::ecs::entity::EntityId;
use khora_core::math::LinearRgba;
use khora_core::renderer::api::gpu_scene::Mesh;

use super::{saved, AssetRef};
use crate::assets::SavedLocalSource;
use crate::ecs::{Transform, World};
use crate::scene::positional::{from_positional, to_positional};
use crate::scene::record::{
    from_record, to_record, EntityRef, RecordError, ReferenceReader, ReferenceWriter,
};
use crate::scene::schema::schema_of;

/// The references of values that hold no entity.
struct NoEntities;

impl ReferenceWriter for NoEntities {
    fn write_entity(&mut self, entity: EntityId) -> EntityRef {
        panic!("a reference holds no entity: {entity:?}")
    }
}

impl ReferenceReader for NoEntities {
    fn read_entity(&mut self, reference: EntityRef) -> Result<EntityId, RecordError> {
        panic!("a reference holds no entity: {reference:?}")
    }
}

/// Every form of a mesh reference.
fn mesh_forms() -> Vec<AssetRef<Mesh>> {
    vec![
        AssetRef::Asset(AssetUUID::new_v5("meshes/rock.gltf")),
        AssetRef::Made(AssetUUID::new()),
        AssetRef::Local(ProceduralMesh::new(
            ProceduralMeshKind::Sphere,
            [0.5, 16.0, 8.0, 0.0],
        )),
    ]
}

/// Every form of a material reference, the inline one naming a texture.
fn material_forms() -> Vec<AssetRef<Box<dyn Material>>> {
    vec![
        AssetRef::Asset(AssetUUID::new_v5("materials/rock.kmat")),
        AssetRef::Made(AssetUUID::new()),
        AssetRef::Local(InlineMaterial::new(Box::new(StandardMaterial {
            base_color: LinearRgba::new(0.8, 0.1, 0.1, 1.0),
            base_color_texture: Some(AssetUUID::new_v5("textures/wall.png")),
            ..StandardMaterial::default()
        }))),
    ]
}

/// Checks that `reference`, written as a field, is in each of the component's
/// saved forms, and reads back from each to a reference naming the same uuid.
fn assert_saved_as_the_component<A>(reference: &AssetRef<A>, name: &str)
where
    A: khora_core::asset::Asset,
    A::LocalSource: SavedLocalSource<A>,
{
    let column: Vec<AssetRef<A>> = vec![reference.clone()];
    let mut world = World::new();
    world.register_component::<AssetRef<A>>(crate::ecs::SemanticDomain::Render);
    let entity = world.spawn((Transform::identity(), reference.clone()));

    let record = to_record(reference, &mut NoEntities).expect("a field writes its record");
    assert_eq!(
        record,
        saved::to_record::<A>(name, &column, 0, &mut NoEntities).expect("a component record"),
        "the record form"
    );
    let back: AssetRef<A> = from_record(&record, &mut NoEntities).expect("the record reads back");
    assert_eq!(back.uuid(), reference.uuid(), "read back from its record");

    let mut bytes = Vec::new();
    to_positional(reference, &mut bytes, &mut NoEntities).expect("a field writes by position");
    let mut snapshot = Vec::new();
    saved::to_snapshot::<A>(&column, 0, &mut snapshot, &mut NoEntities)
        .expect("a component snapshot");
    assert_eq!(bytes, snapshot, "the snapshot form");
    let back: AssetRef<A> =
        from_positional(&bytes, &mut NoEntities).expect("the snapshot form reads back");
    assert_eq!(
        back.uuid(),
        reference.uuid(),
        "read back from its snapshot form"
    );

    let json = serde_json::to_value(reference).expect("a field writes its JSON");
    assert_eq!(
        Some(&json),
        saved::to_json::<A>(&world, entity).as_ref(),
        "the JSON form"
    );
    let back: AssetRef<A> = serde_json::from_value(json).expect("the JSON reads back");
    assert_eq!(back.uuid(), reference.uuid(), "read back from its JSON");
}
