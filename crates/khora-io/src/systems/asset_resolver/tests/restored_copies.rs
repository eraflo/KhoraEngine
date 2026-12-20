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

//! Copies asked back: a shed copy a residency needs is read again, a local
//! source rebuilt from the reference carrying it, a project asset from its
//! file, each under the generation it kept.

use khora_core::asset::{kinds, AssetKind};
use khora_data::assets::{AssetValueRegistration, Restores};

use super::watched_references::{kmat, Project};
use super::*;

/// The `.kmat` path of the material a component names.
const WALL: &str = "materials/wall.kmat";

/// Sheds the copy of `kind` the store holds under `uuid`, as the eviction sheds it.
fn shed(store: &AssetStore, kind: AssetKind, uuid: AssetUUID) {
    let binding = AssetValueRegistration::of_kind(kind).expect("the kind is bound");
    assert!((binding.shed)(store, uuid), "the premise: the copy is shed");
}

/// Returns the generation of the material the store keeps under `uuid`.
fn material_generation(store: &AssetStore, uuid: AssetUUID) -> Option<u64> {
    store
        .store::<Box<dyn Material>>()
        .read()
        .expect("the store's lock")
        .generation(&uuid)
}

/// Returns the kinds of the material arrivals under `uuid` since the last [`watch`].
fn material_arrivals(store: &AssetStore, uuid: AssetUUID) -> Vec<ArrivalKind> {
    arrived::<Box<dyn Material>>(store)
        .into_iter()
        .filter(|arrival| arrival.uuid == uuid)
        .map(|arrival| arrival.kind)
        .collect()
}

/// **A local source is rebuilt on restore.**
///
/// An inline material is built into the store, then shed and asked back: it
/// is built again from the reference carrying it, under its generation, with
/// no decode filed.
#[test]
fn a_local_source_is_rebuilt_on_restore() {
    let project = Project::new(&[]);
    let mut world = World::new();
    let entity = world.spawn(AssetRef::<Box<dyn Material>>::Local(InlineMaterial::new(
        Box::new(StandardMaterial {
            roughness: 0.3,
            ..Default::default()
        }),
    )));
    project.frame(&mut world);
    let local = material_uuid(&world, entity);
    let generation = material_generation(&project.store, local)
        .expect("the premise: the inline material is built");
    watch::<Box<dyn Material>>(&project.store);
    shed(&project.store, kinds::MATERIAL, local);

    project
        .store
        .ledger::<Restores>()
        .request(local, kinds::MATERIAL);
    project.frame(&mut world);

    assert_eq!(
        project.stored_roughness(&local),
        Some(0.3),
        "rebuilt from the reference carrying it"
    );
    assert_eq!(
        material_generation(&project.store, local),
        Some(generation),
        "under the generation it kept"
    );
    assert_eq!(
        material_arrivals(&project.store, local),
        vec![ArrivalKind::Shed, ArrivalKind::Restored]
    );
    assert_eq!(project.decode(), 0, "no decode is filed");
    assert!(
        project.store.ledger::<Restores>().take().is_empty(),
        "the restore asked is taken"
    );
}

/// **A pinned local source is rebuilt on restore with no entity carrying it.**
///
/// An inline material is built, pinned by its reference as a game pins it,
/// and its entity despawned: the pin alone names it, so the eviction may
/// shed it. Asked back, it is rebuilt from the pinned source under its
/// generation, as when a component carries it.
#[test]
fn a_pinned_local_source_is_rebuilt_on_restore() {
    use khora_data::assets::AssetPins;

    let project = Project::new(&[]);
    let mut world = World::new();
    let inline =
        AssetRef::<Box<dyn Material>>::Local(InlineMaterial::new(Box::new(StandardMaterial {
            roughness: 0.3,
            ..Default::default()
        })));
    let entity = world.spawn(inline.clone());
    project.frame(&mut world);
    let local = material_uuid(&world, entity);
    let generation = material_generation(&project.store, local)
        .expect("the premise: the inline material is built");
    project
        .store
        .ledger::<AssetPins>()
        .pin_reference("level", &inline);
    assert!(
        world.despawn(entity),
        "the premise: its entity is despawned"
    );
    project.frame(&mut world);
    shed(&project.store, kinds::MATERIAL, local);

    project
        .store
        .ledger::<Restores>()
        .request(local, kinds::MATERIAL);
    project.frame(&mut world);

    assert_eq!(
        project.stored_roughness(&local),
        Some(0.3),
        "rebuilt from the pin naming it"
    );
    assert_eq!(
        material_generation(&project.store, local),
        Some(generation),
        "under the generation it kept"
    );
}

/// **A local shed while one scope kept its source is rebuilt after that scope goes.**
///
/// One scope pins an inline material by its reference, keeping its source;
/// another names it alone. Its entity despawned, the kept source lets it be
/// shed. The first scope is unpinned: the second still pins it, and asked
/// back it is rebuilt, or it is left with no bytes and no way to get them.
#[test]
fn a_local_shed_under_a_kept_source_is_rebuilt_after_that_scope_goes() {
    use khora_core::asset::{NamedAsset, ReferenceForm};
    use khora_data::assets::AssetPins;

    let project = Project::new(&[]);
    let mut world = World::new();
    let inline =
        AssetRef::<Box<dyn Material>>::Local(InlineMaterial::new(Box::new(StandardMaterial {
            roughness: 0.3,
            ..Default::default()
        })));
    let entity = world.spawn(inline.clone());
    project.frame(&mut world);
    let local = material_uuid(&world, entity);
    let pins = project.store.ledger::<AssetPins>();
    pins.pin_reference("kept", &inline);
    pins.pin(
        "named",
        NamedAsset {
            uuid: local,
            kind: kinds::MATERIAL,
            form: ReferenceForm::Local,
        },
    );
    assert!(
        world.despawn(entity),
        "the premise: its entity is despawned"
    );
    project.frame(&mut world);
    assert!(
        !pins.pins_local_without_source(local, kinds::MATERIAL),
        "the premise: a scope keeps its source, so it may be shed"
    );
    shed(&project.store, kinds::MATERIAL, local);

    pins.unpin("kept");
    project
        .store
        .ledger::<Restores>()
        .request(local, kinds::MATERIAL);
    project.frame(&mut world);

    assert_eq!(
        project.stored_roughness(&local),
        Some(0.3),
        "still pinned, it is rebuilt when asked back"
    );
}

/// **A project asset asked back is read again from its file.**
///
/// A material a component names is served, then shed and asked back: its
/// decode is filed once, and it lands under its generation.
#[test]
fn a_project_asset_asked_back_is_read_again_from_its_file() {
    let project = Project::new(&[(WALL, kmat(0.5, None))]);
    let wall = AssetUUID::new_v5(WALL);
    let mut world = World::new();
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(wall));
    resolve_settled(&mut world, &project.runtime);
    project.frame(&mut world);
    let generation =
        material_generation(&project.store, wall).expect("the premise: the material landed");
    watch::<Box<dyn Material>>(&project.store);
    shed(&project.store, kinds::MATERIAL, wall);

    project
        .store
        .ledger::<Restores>()
        .request(wall, kinds::MATERIAL);
    project.frame(&mut world);
    assert_eq!(project.decode(), 1, "its decode is filed once");
    project.frame(&mut world);

    assert_eq!(
        project.stored_roughness(&wall),
        Some(0.5),
        "read again from its file"
    );
    assert_eq!(
        material_generation(&project.store, wall),
        Some(generation),
        "under the generation it kept"
    );
    assert_eq!(
        material_arrivals(&project.store, wall),
        vec![ArrivalKind::Shed, ArrivalKind::Restored]
    );
    assert_eq!(project.decode(), 0, "and is not asked again");
}

/// **A restore a full backlog refused is filed again.**
///
/// The shed material is asked back while the decode backlog is full: once the
/// backlog has room, its decode is filed again and it lands under its generation.
#[test]
fn a_restore_a_full_backlog_refused_is_filed_again() {
    let project = Project::new(&[(WALL, kmat(0.5, None))]);
    let wall = AssetUUID::new_v5(WALL);
    let mut world = World::new();
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(wall));
    resolve_settled(&mut world, &project.runtime);
    project.frame(&mut world);
    let generation =
        material_generation(&project.store, wall).expect("the premise: the material landed");
    shed(&project.store, kinds::MATERIAL, wall);
    let requests = project
        .service
        .lock()
        .expect("the service's lock")
        .decode_requests();
    let dropped = requests.dropped();
    let mut filler = 0;
    while requests.dropped() == dropped {
        requests.send(khora_core::asset::DecodeRequest {
            uuid: AssetUUID::new_v5(&format!("filler/{filler}")),
            type_id: TypeId::of::<Box<dyn Material>>(),
            generation: 0,
        });
        filler += 1;
    }

    project
        .store
        .ledger::<Restores>()
        .request(wall, kinds::MATERIAL);
    project.frame(&mut world);
    requests.drain();
    for _ in 0..3 {
        project.frame(&mut world);
        project.decode();
    }
    project.frame(&mut world);

    assert_eq!(
        project.stored_roughness(&wall),
        Some(0.5),
        "the refused restore is filed again and lands"
    );
    assert_eq!(
        material_generation(&project.store, wall),
        Some(generation),
        "under the generation it kept"
    );
}

/// **A shed local source is rebuilt only when asked back.**
///
/// An inline material is built, then shed. Another stored value goes: the
/// resolver reads every reference again to ask what is still named, and the
/// shed material, which no residency asked back, stays shed.
#[test]
fn a_shed_local_source_is_rebuilt_only_when_asked_back() {
    let project = Project::new(&[]);
    let mut world = World::new();
    let entity = world.spawn(AssetRef::<Box<dyn Material>>::Local(InlineMaterial::new(
        Box::new(StandardMaterial {
            roughness: 0.3,
            ..Default::default()
        }),
    )));
    project.frame(&mut world);
    let local = material_uuid(&world, entity);
    let other = AssetUUID::new_v5("materials/other.kmat");
    project
        .store
        .store::<Box<dyn Material>>()
        .write()
        .expect("the store's lock")
        .insert(
            other,
            AssetHandle::new(Box::new(StandardMaterial::default()) as Box<dyn Material>),
        );
    project.frame(&mut world);
    shed(&project.store, kinds::MATERIAL, local);

    project
        .store
        .store::<Box<dyn Material>>()
        .write()
        .expect("the store's lock")
        .remove(&other);
    project.frame(&mut world);

    assert!(
        project
            .store
            .store::<Box<dyn Material>>()
            .read()
            .expect("the store's lock")
            .is_shed(&local),
        "nothing asked it back: it stays shed"
    );
}

/// **A restore whose file does not decode is not filed again until it changes.**
///
/// The shed material's file is saved broken: its reload fails, and the copy
/// it had stays the one served. Asked back, its file is decoded once, fails,
/// and is not decoded again on every frame while the file stays the same.
#[test]
fn a_restore_whose_file_does_not_decode_is_not_filed_again_until_it_changes() {
    let project = Project::new(&[(WALL, kmat(0.5, None))]);
    let wall = AssetUUID::new_v5(WALL);
    let mut world = World::new();
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(wall));
    resolve_settled(&mut world, &project.runtime);
    project.frame(&mut world);
    shed(&project.store, kinds::MATERIAL, wall);
    project.write(WALL, b"not a material");
    project.invalidate(&wall);
    for _ in 0..4 {
        project.frame(&mut world);
        project.decode();
    }
    project.frame(&mut world);
    assert_eq!(
        project.decode(),
        0,
        "the premise: the broken reload settled"
    );

    project
        .store
        .ledger::<Restores>()
        .request(wall, kinds::MATERIAL);
    let mut decodes = 0;
    for _ in 0..6 {
        project.frame(&mut world);
        decodes += project.decode();
    }

    assert!(
        decodes <= 1,
        "the broken file is decoded once, not on every frame: {decodes} decodes"
    );
}
