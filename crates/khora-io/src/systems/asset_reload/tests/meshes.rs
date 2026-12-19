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

//! Meshes: a modified mesh replaced in the store, one gone from the index
//! dropped.

use super::*;

/// The modified mesh is replaced in the store, under the same uuid: the
/// arrival the mesh residency makes its GPU copy again on.
#[test]
fn a_modified_mesh_reaches_its_entities_and_is_replaced_in_the_store() {
    let obj_path = "meshes/shape.obj";
    let mesh = AssetUUID::new_v5(obj_path);
    let project = Project::new(&[(obj_path, TRIANGLE_OBJ.as_bytes().to_vec())]);
    let mut world = World::new();
    let entity = world.spawn(AssetRef::<Mesh>::Asset(mesh));
    project.tick(&mut world);
    assert_eq!(
        mesh_of(&project, &world, entity)
            .expect("the triangle resolves")
            .positions
            .len(),
        3
    );
    project.watch::<Mesh>();

    project.write(obj_path, QUAD_OBJ.as_bytes());
    project.invalidate(&mesh);
    project.tick(&mut world);

    let resolved =
        mesh_of(&project, &world, entity).expect("the store keeps the mesh the entity names");
    assert_eq!(mesh_ref_uuid(&world, entity), mesh, "the same uuid");
    assert_eq!(resolved.positions.len(), 6, "the quad's vertices");
    assert_eq!(
        project
            .stored_mesh(&mesh)
            .expect("the store holds it")
            .positions
            .len(),
        6,
        "the store serves the modified mesh"
    );
    assert_eq!(
        project.arrived::<Mesh>(&mesh),
        vec![ArrivalKind::Replaced],
        "replaced once in the store: the residency makes its GPU copy again"
    );
}

#[test]
fn an_asset_gone_from_the_index_is_dropped() {
    let obj_path = "meshes/gone.obj";
    let mesh = AssetUUID::new_v5(obj_path);
    let project = Project::new(&[(obj_path, TRIANGLE_OBJ.as_bytes().to_vec())]);
    let mut world = World::new();
    let entity = world.spawn(AssetRef::<Mesh>::Asset(mesh));
    project.tick(&mut world);
    project.watch::<Mesh>();

    project.remove_and_reindex(obj_path);
    project.invalidate(&mesh);
    project.tick(&mut world);

    assert!(
        mesh_of(&project, &world, entity).is_none(),
        "the store holds no copy of the deleted mesh the entity names"
    );
    assert!(project.stored_mesh(&mesh).is_none(), "the store drops it");
    assert_eq!(
        project.arrived::<Mesh>(&mesh),
        vec![ArrivalKind::Gone],
        "gone from the store: the residency retires its GPU copy"
    );
    assert!(
        world.get::<AssetRef<Mesh>>(entity).is_some(),
        "the authored reference is the author's, and stays"
    );
}

/// A mesh copy no entity names, its file deleted and the folder listed again.
///
/// The copy is dropped on the frame the change is seen, with no decode.
#[test]
fn an_asset_gone_from_the_index_is_dropped_even_when_nothing_names_it() {
    let obj_path = "meshes/unnamed_gone.obj";
    let mesh = AssetUUID::new_v5(obj_path);
    let project = Project::new(&[(obj_path, TRIANGLE_OBJ.as_bytes().to_vec())]);
    let mut world = World::new();
    let entity = world.spawn(AssetRef::<Mesh>::Asset(mesh));
    project.tick(&mut world);
    world.despawn(entity);
    project.tick(&mut world);
    assert!(
        project.stored_mesh(&mesh).is_some(),
        "the premise: the store keeps the mesh nothing names"
    );
    project.watch::<Mesh>();

    project.remove_and_reindex(obj_path);
    project.invalidate(&mesh);
    project.frame(&mut world);

    assert_eq!(project.decode(), 0, "a file gone is not decoded");
    assert!(project.stored_mesh(&mesh).is_none(), "the store drops it");
    assert_eq!(
        project.arrived::<Mesh>(&mesh),
        vec![ArrivalKind::Gone],
        "gone from the store: the residency retires its GPU copy"
    );
}

/// **A shed mesh gone from the index is dropped.**
///
/// The mesh an entity names was shed once on the GPU; its file is deleted and
/// the folder listed again. As a held copy would be, it leaves the store as
/// gone, so its GPU copy is retired and it stops being drawn.
#[test]
fn a_shed_asset_gone_from_the_index_is_dropped() {
    let obj_path = "meshes/shed_gone.obj";
    let mesh = AssetUUID::new_v5(obj_path);
    let project = Project::new(&[(obj_path, TRIANGLE_OBJ.as_bytes().to_vec())]);
    let mut world = World::new();
    world.spawn(AssetRef::<Mesh>::Asset(mesh));
    project.tick(&mut world);
    assert!(
        project.store.store::<Mesh>().write().unwrap().shed(&mesh),
        "the premise: the mesh is shed"
    );
    project.watch::<Mesh>();

    project.remove_and_reindex(obj_path);
    project.invalidate(&mesh);
    project.tick(&mut world);

    assert!(
        !project.store.store::<Mesh>().read().unwrap().knows(&mesh),
        "the store drops the shed mesh"
    );
    assert_eq!(
        project.arrived::<Mesh>(&mesh),
        vec![ArrivalKind::Gone],
        "gone from the store: the residency retires its GPU copy"
    );
}

/// **A shed mesh edited on disk is replaced in the store.**
///
/// The mesh an entity names was shed; its file is saved with other vertices.
/// The new mesh lands as a change, under a new generation, the arrival the
/// mesh residency makes its GPU copy again on.
#[test]
fn a_shed_mesh_edited_on_disk_is_replaced() {
    let obj_path = "meshes/shed_edited.obj";
    let mesh = AssetUUID::new_v5(obj_path);
    let project = Project::new(&[(obj_path, TRIANGLE_OBJ.as_bytes().to_vec())]);
    let mut world = World::new();
    world.spawn(AssetRef::<Mesh>::Asset(mesh));
    project.tick(&mut world);
    let generation = project
        .store
        .store::<Mesh>()
        .read()
        .unwrap()
        .generation(&mesh);
    assert!(
        project.store.store::<Mesh>().write().unwrap().shed(&mesh),
        "the premise: the mesh is shed"
    );
    project.watch::<Mesh>();

    project.write(obj_path, QUAD_OBJ.as_bytes());
    project.invalidate(&mesh);
    project.tick(&mut world);

    assert_eq!(
        project.stored_mesh(&mesh).map(|mesh| mesh.positions.len()),
        Some(6),
        "the store holds the quad"
    );
    assert_ne!(
        project
            .store
            .store::<Mesh>()
            .read()
            .unwrap()
            .generation(&mesh),
        generation,
        "a new generation"
    );
    assert_eq!(project.arrived::<Mesh>(&mesh), vec![ArrivalKind::Replaced]);
}
