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

//! The references of the rows written since a tick: every holder is observed,
//! and its changed rows alone are read.

use super::*;
use crate::assets::{declared_references_changed, AssetStore};
use crate::ecs::Tick;

/// How the rows of a holder written since a tick are read.
type ChangedScan = fn(&World, Tick, &AssetStore, &mut Vec<NamedAsset>);

/// The changed-rows scan of the component `key`, if it is a holder of references.
fn changed_scan(key: ComponentKey) -> Option<ChangedScan> {
    AssetReferenceRegistration::holders().find_map(|registration| match registration.scan {
        ReferenceScan::Component {
            key: of,
            scan_changed,
            ..
        } if of() == key => Some(scan_changed),
        _ => None,
    })
}

/// What `scan` finds in `world` since `since`, building into `store`, each asset once.
fn scanned_since(
    scan: ChangedScan,
    world: &World,
    since: Tick,
    store: &AssetStore,
) -> HashSet<NamedAsset> {
    let mut out = Vec::new();
    scan(world, since, store, &mut out);
    out.into_iter().collect()
}

/// A `Loadout` showing `mesh`, with no icon and no font.
fn showing(mesh: AssetRef<Mesh>) -> Loadout {
    Loadout {
        mesh,
        icon: None,
        fonts: Vec::new(),
    }
}

/// Ends the run in progress, and returns its tick: what is written next is
/// written since it.
fn tick_passed(world: &mut World) -> Tick {
    let seen = world.begin_run();
    world.end_run();
    seen
}

/// A new world observes every component holding references, so a write to
/// one is told apart row by row.
#[test]
fn a_new_world_observes_every_reference_holder() {
    let world = World::new();
    let unobserved: Vec<&str> = AssetReferenceRegistration::holders()
        .filter_map(|registration| match registration.scan {
            ReferenceScan::Component { key, .. } if !world.is_observed(key()) => {
                Some(registration.holder)
            }
            _ => None,
        })
        .collect();
    assert!(
        unobserved.is_empty(),
        "holders a new world does not observe: {unobserved:?}"
    );
}

/// A scan since a tick lists only what the rows written since name, and
/// builds the local source one of them carries; since `Tick(0)` it lists
/// every row.
#[test]
fn only_changed_rows_are_scanned() {
    let scan = changed_scan(ComponentKey::of::<Loadout>())
        .expect("`Loadout` holds references: it is registered");
    let mut world = world();
    let [rock, ore, gem] =
        ["meshes/rock.gltf", "meshes/ore.gltf", "meshes/gem.gltf"].map(AssetUUID::new_v5);
    let entities = [rock, ore, gem]
        .map(|mesh| world.spawn((Transform::identity(), showing(AssetRef::Asset(mesh)))));
    let seen = tick_passed(&mut world);

    let sphere = ProceduralMesh::new(ProceduralMeshKind::Sphere, [0.5, 16.0, 16.0, 0.0]);
    let carved = LocalSource::<Mesh>::uuid(&sphere);
    assert!(world.set_component(entities[1], showing(AssetRef::Local(sphere))));
    let store = AssetStore::new();

    assert_eq!(
        scanned_since(scan, &world, seen, &store),
        HashSet::from([local(carved, kinds::MESH)]),
        "only the row written since the tick is read"
    );
    assert!(
        store
            .store::<Mesh>()
            .read()
            .expect("the store's lock")
            .contains(&carved),
        "the local source a changed row carries is built into the store"
    );
    assert_eq!(
        scanned_since(scan, &world, Tick(0), &store),
        HashSet::from([
            named(rock, kinds::MESH),
            local(carved, kinds::MESH),
            named(gem, kinds::MESH),
        ]),
        "since `Tick(0)`, every row is read"
    );
}

/// A scan of the declared components since a tick lists only what their
/// rows written since name; since `Tick(0)` it lists every row.
#[test]
fn only_changed_declared_rows_are_scanned() {
    let mut world = World::new();
    let gun = declare_gun(&mut world);
    world.observe(gun);
    let bullet = AssetUUID::new_v5("prefabs/bullet.kprefab");
    let rocket = AssetUUID::new_v5("prefabs/rocket.kprefab");
    spawn_gun(
        &mut world,
        gun,
        &[(
            "bullet",
            ScriptValue::Asset(khora_core::script::ScriptAsset::new(
                khora_core::asset::NamedAsset::asset(bullet, kinds::PREFAB),
            )),
        )],
    );
    let seen = tick_passed(&mut world);
    spawn_gun(
        &mut world,
        gun,
        &[(
            "bullet",
            ScriptValue::Asset(khora_core::script::ScriptAsset::new(
                khora_core::asset::NamedAsset::asset(rocket, kinds::PREFAB),
            )),
        )],
    );

    let mut since = Vec::new();
    declared_references_changed(&world, seen, &mut since);
    assert_eq!(
        since.into_iter().collect::<HashSet<_>>(),
        HashSet::from([named(rocket, kinds::PREFAB)]),
        "only the row written since the tick is read"
    );

    let mut every = Vec::new();
    declared_references_changed(&world, Tick(0), &mut every);
    assert_eq!(
        every.into_iter().collect::<HashSet<_>>(),
        HashSet::from([named(bullet, kinds::PREFAB), named(rocket, kinds::PREFAB)]),
        "since `Tick(0)`, every row is read"
    );
}
