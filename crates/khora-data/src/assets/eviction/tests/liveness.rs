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

//! Liveness by reference: a GPU copy is kept while a reference names it,
//! in a component, a resource or a script field, and evicted once none does.

use khora_core::asset::kinds;
use khora_core::script::{ErgonType, ScriptValue};

use super::*;
use crate::ecs::{
    AssetRef, ComponentProvenance, FieldKind, PackedField, PackedLayout, RuntimeComponentDecl,
    SemanticDomain, Transform,
};

/// Returns whether the GPU store of `A` holds a copy under `uuid`.
fn resident<A: khora_core::asset::Stored>(store: &AssetStore, uuid: &AssetUUID) -> bool {
    store.store::<A>().read().unwrap().contains(uuid)
}

/// **A GPU mesh no reference names is evicted.**
///
/// Kept while an entity's `AssetRef<Mesh>` names its uuid; once that last
/// reference is removed, the next tick frees it.
#[test]
fn a_gpu_copy_no_reference_names_is_evicted() {
    let store = AssetStore::new();
    let mut world = World::new();
    let uuid = AssetUUID::new();
    store
        .store::<GpuMesh>()
        .write()
        .unwrap()
        .insert(uuid, AssetHandle::new(mesh_with_buffers(30, 31)));
    let entity = world.spawn(AssetRef::<Mesh>::Asset(uuid));
    let device = Arc::new(DestroyRecorder::default());
    let runtime = runtime_with(&store, device.clone());
    let mut eviction = AssetEviction::new();

    eviction.tick(&world, &runtime);
    assert!(
        resident::<GpuMesh>(&store, &uuid),
        "a GPU mesh an AssetRef<Mesh> names is kept"
    );

    world
        .remove_component::<AssetRef<Mesh>>(entity)
        .expect("the entity holds an AssetRef<Mesh>");
    eviction.tick(&world, &runtime);
    assert!(
        !resident::<GpuMesh>(&store, &uuid),
        "no reference names it any more: it is evicted"
    );
    assert_eq!(
        device.buffers(),
        HashSet::from([BufferId(30), BufferId(31)]),
        "its buffers are given back"
    );
}

/// **A GPU material no reference names is evicted, through its residency's release.**
///
/// Its release gives back its bind group and buffer; the views it binds are
/// its textures' copies, left to them.
#[test]
fn a_gpu_material_no_reference_names_is_evicted() {
    let store = AssetStore::new();
    let mut world = World::new();
    let uuid = AssetUUID::new();
    store
        .store::<GpuMaterial>()
        .write()
        .unwrap()
        .insert(uuid, AssetHandle::new(textured_material(40)));
    let entity = world.spawn(AssetRef::<Box<dyn Material>>::Asset(uuid));
    let device = Arc::new(DestroyRecorder::default());
    let runtime = runtime_with(&store, device.clone());
    let mut eviction = AssetEviction::new();

    eviction.tick(&world, &runtime);
    assert!(
        resident::<GpuMaterial>(&store, &uuid),
        "a GPU material an AssetRef<Box<dyn Material>> names is kept"
    );

    world.despawn(entity);
    eviction.tick(&world, &runtime);
    assert!(
        !resident::<GpuMaterial>(&store, &uuid),
        "no reference names it any more: it is evicted"
    );
    assert_eq!(device.bind_groups(), vec![BindGroupId(41)]);
    assert_eq!(device.buffers(), HashSet::from([BufferId(40)]));
    assert!(
        device.views().is_empty(),
        "the view it binds is its texture's copy, not the material's"
    );
}

/// **A GPU mesh still named is kept.**
///
/// One of the two entities naming it goes; the other still names it.
#[test]
fn a_gpu_copy_still_named_is_kept() {
    let store = AssetStore::new();
    let mut world = World::new();
    let uuid = AssetUUID::new();
    cache_mesh(&store, uuid);
    let gone = world.spawn(AssetRef::<Mesh>::Asset(uuid));
    world.spawn(AssetRef::<Mesh>::Asset(uuid));
    world.despawn(gone);
    let device = Arc::new(DestroyRecorder::default());

    AssetEviction::new().tick(&world, &runtime_with(&store, device.clone()));

    assert!(
        resident::<GpuMesh>(&store, &uuid),
        "the GPU mesh another entity still names is kept"
    );
    assert_eq!(device.buffer_destroys(), 0, "nothing is given back");
}

/// **A GPU material still named is kept.**
///
/// Named by an inline `AssetRef<Box<dyn Material>>`, whose uuid is its content's.
#[test]
fn a_gpu_material_still_named_is_kept() {
    let store = AssetStore::new();
    let mut world = World::new();
    let reference = AssetRef::<Box<dyn Material>>::Local(InlineMaterial::new(Box::new(
        khora_core::asset::StandardMaterial::default(),
    )));
    let uuid = reference.uuid();
    cache_material(&store, uuid);
    let gone = world.spawn(reference.clone());
    world.spawn(reference);
    world.despawn(gone);
    let device = Arc::new(DestroyRecorder::default());

    AssetEviction::new().tick(&world, &runtime_with(&store, device.clone()));

    assert!(
        resident::<GpuMaterial>(&store, &uuid),
        "the GPU material another entity still names is kept"
    );
    assert!(device.bind_groups().is_empty(), "nothing is given back");
}

/// **A GPU mesh a script field names is kept.**
///
/// No component names it, only the field of a component a script declared;
/// once that entity goes, the next tick frees it.
#[test]
fn a_gpu_mesh_a_script_field_names_is_kept() {
    let store = AssetStore::new();
    let mut world = World::new();
    let uuid = AssetUUID::new_v5("meshes/turret.obj");
    cache_mesh(&store, uuid);
    let ty = ErgonType::Optional(Box::new(ErgonType::Asset(kinds::MESH)));
    let layout = PackedLayout::typed(
        vec![PackedField {
            name: "body".to_owned(),
            kind: FieldKind::of(&ty),
            default: ScriptValue::Null,
        }],
        vec![ty],
    )
    .expect("a valid layout");
    let turret = world
        .register_runtime_component(RuntimeComponentDecl {
            name: "Turret".to_owned(),
            domain: SemanticDomain::Spatial,
            provenance: ComponentProvenance::Authored,
            resumable: false,
            layout,
        })
        .expect("`Turret` registers");
    let entity = world.spawn(Transform::identity());
    world
        .add_runtime_component(
            entity,
            turret,
            &ScriptValue::Struct(vec![(
                "body".to_owned(),
                ScriptValue::Asset(khora_core::script::ScriptAsset::new(
                    khora_core::asset::NamedAsset::asset(uuid, kinds::MESH),
                )),
            )]),
        )
        .expect("`Turret` attaches");
    let runtime = runtime_with(&store, Arc::new(DestroyRecorder::default()));
    let mut eviction = AssetEviction::new();

    eviction.tick(&world, &runtime);
    assert!(
        resident::<GpuMesh>(&store, &uuid),
        "a GPU mesh a script field names is kept"
    );

    world.despawn(entity);
    eviction.tick(&world, &runtime);
    assert!(
        !resident::<GpuMesh>(&store, &uuid),
        "nothing names it any more: it is evicted"
    );
}

/// **A GPU mesh a reference to a mesh made in code names is kept.**
///
/// The editor's procedural meshes are named by `AssetRef::Made`: their copy
/// is kept while that reference names it, and evicted once none does.
#[test]
fn a_gpu_mesh_a_made_reference_names_is_kept() {
    let store = AssetStore::new();
    let mut world = World::new();
    let uuid = AssetUUID::new();
    cache_mesh(&store, uuid);
    let entity = world.spawn(AssetRef::<Mesh>::Made(uuid));
    let device = Arc::new(DestroyRecorder::default());
    let runtime = runtime_with(&store, device.clone());
    let mut eviction = AssetEviction::new();

    eviction.tick(&world, &runtime);
    assert!(
        resident::<GpuMesh>(&store, &uuid),
        "a GPU mesh an `AssetRef::Made` names is kept"
    );

    world.despawn(entity);
    eviction.tick(&world, &runtime);
    assert!(
        !resident::<GpuMesh>(&store, &uuid),
        "no reference names it any more: it is evicted"
    );
}
