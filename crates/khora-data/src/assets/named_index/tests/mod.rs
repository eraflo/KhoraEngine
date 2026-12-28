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

//! The named index against the full scan: what a refresh reads again, and that it answers as the scan.

mod laid_photos;
mod matches_the_scan;

use khora_core::asset::{
    kinds, AssetHandle, AssetKind, AssetUUID, Material, NamedAsset, StandardMaterial,
};
use khora_core::renderer::api::gpu_scene::Mesh;
use khora_core::script::{ErgonType, ScriptValue};
use khora_core::Runtime;

use super::NamedIndex;
use crate::assets::{AssetPins, AssetStore, NamedSet};
use crate::ecs::{
    AssetRef, ComponentKey, ComponentProvenance, FieldKind, PackedField, PackedLayout,
    RuntimeComponentDecl, SemanticDomain, Transform, World,
};

/// The layout of `Turret { <kind>? shot; }`, a script's component naming one asset of `kind`.
fn turret_layout(kind: AssetKind) -> PackedLayout {
    let ty = ErgonType::Optional(Box::new(ErgonType::Asset(kind)));
    PackedLayout::typed(
        vec![PackedField {
            name: "shot".to_owned(),
            kind: FieldKind::of(&ty),
            default: ScriptValue::Null,
        }],
        vec![ty],
    )
    .expect("a valid layout")
}

/// Declares `Turret { <kind>? shot; }` in `world`; returns its key.
fn declare_turret(world: &mut World, kind: AssetKind) -> ComponentKey {
    world
        .register_runtime_component(RuntimeComponentDecl {
            name: "NamedIndexTurret".to_owned(),
            domain: SemanticDomain::Spatial,
            provenance: ComponentProvenance::Authored,
            resumable: false,
            layout: turret_layout(kind),
        })
        .expect("`Turret` registers")
}

/// A `Turret` row whose shot names `uuid`.
fn shooting(uuid: AssetUUID) -> ScriptValue {
    ScriptValue::Struct(vec![(
        "shot".to_owned(),
        ScriptValue::Asset(khora_core::script::ScriptAsset::new(
            khora_core::asset::NamedAsset::asset(uuid, kinds::SOUND),
        )),
    )])
}

/// A material whose base colour names `texture`.
fn painted(texture: AssetUUID) -> Box<dyn Material> {
    Box::new(StandardMaterial {
        base_color_texture: Some(texture),
        ..Default::default()
    })
}

/// Puts `material` into `store` under `uuid`, replacing what it held there.
fn store_material(store: &AssetStore, uuid: AssetUUID, material: Box<dyn Material>) {
    store
        .store::<Box<dyn Material>>()
        .write()
        .expect("the store's lock")
        .insert(uuid, AssetHandle::new(material));
}

/// Refreshes `index` and asserts it answers as the full scan; returns how many pages it read again.
fn refresh_exact(
    index: &mut NamedIndex,
    world: &World,
    runtime: &Runtime,
    store: &AssetStore,
) -> usize {
    index.refresh(world, runtime, store);
    assert_eq!(
        *index.named(),
        NamedSet::scan(world, runtime, store),
        "the index answers as the full scan"
    );
    index.pages_recounted()
}

/// **A refresh with no write since the last reads no page.**
///
/// The first refresh reads both pages holding a reference; the clock moves
/// and nothing is written: the second reads none, and answers the same.
#[test]
fn a_quiet_refresh_reads_no_page() {
    let rock = AssetUUID::new_v5("meshes/rock.obj");
    let stone = AssetUUID::new_v5("meshes/stone.obj");
    let brick = AssetUUID::new_v5("materials/brick.kmat");
    let (store, runtime) = (AssetStore::new(), Runtime::default());
    let mut world = World::new();
    world.spawn(AssetRef::<Mesh>::Asset(rock));
    world.spawn((
        AssetRef::<Mesh>::Asset(stone),
        AssetRef::<Box<dyn Material>>::Asset(brick),
    ));
    let mut index = NamedIndex::default();
    assert_eq!(
        refresh_exact(&mut index, &world, &runtime, &store),
        2,
        "the first refresh reads every page holding a reference"
    );

    world.end_run();

    assert_eq!(
        refresh_exact(&mut index, &world, &runtime, &store),
        0,
        "no write: no page read again"
    );
    assert!(index.named().names(rock, kinds::MESH));
}

/// **A despawn reads again only the page its entity left.**
///
/// Two archetypes hold references; one entity of the first goes. Only its
/// page is read again, and what only it named is not named.
#[test]
fn a_despawn_reads_only_its_page() {
    let rock = AssetUUID::new_v5("meshes/rock.obj");
    let pebble = AssetUUID::new_v5("meshes/pebble.obj");
    let stone = AssetUUID::new_v5("meshes/stone.obj");
    let brick = AssetUUID::new_v5("materials/brick.kmat");
    let (store, runtime) = (AssetStore::new(), Runtime::default());
    let mut world = World::new();
    let leaving = world.spawn(AssetRef::<Mesh>::Asset(rock));
    world.spawn(AssetRef::<Mesh>::Asset(pebble));
    world.spawn((
        AssetRef::<Mesh>::Asset(stone),
        AssetRef::<Box<dyn Material>>::Asset(brick),
    ));
    let mut index = NamedIndex::default();
    refresh_exact(&mut index, &world, &runtime, &store);
    assert!(index.named().names(rock, kinds::MESH), "the premise: named");

    world.end_run();
    assert!(world.despawn(leaving));

    assert_eq!(
        refresh_exact(&mut index, &world, &runtime, &store),
        1,
        "only the page the entity left is read again"
    );
    assert!(!index.named().names(rock, kinds::MESH), "nothing names it");
    assert!(
        index.named().names(pebble, kinds::MESH),
        "its neighbour does"
    );
}

/// **A reference written through `Mut` reads again only its page.**
///
/// The written row's mesh is named under its new uuid, and the old uuid is not.
#[test]
fn a_written_reference_reads_only_its_page() {
    let rock = AssetUUID::new_v5("meshes/rock.obj");
    let stone = AssetUUID::new_v5("meshes/stone.obj");
    let slate = AssetUUID::new_v5("meshes/slate.obj");
    let brick = AssetUUID::new_v5("materials/brick.kmat");
    let (store, runtime) = (AssetStore::new(), Runtime::default());
    let mut world = World::new();
    world.spawn(AssetRef::<Mesh>::Asset(rock));
    let written = world.spawn((
        AssetRef::<Mesh>::Asset(stone),
        AssetRef::<Box<dyn Material>>::Asset(brick),
    ));
    let mut index = NamedIndex::default();
    refresh_exact(&mut index, &world, &runtime, &store);

    world.end_run();
    *world
        .get_mut::<AssetRef<Mesh>>(written)
        .expect("the entity holds a mesh") = AssetRef::Asset(slate);

    assert_eq!(
        refresh_exact(&mut index, &world, &runtime, &store),
        1,
        "only the written row's page is read again"
    );
    assert!(index.named().names(slate, kinds::MESH), "the new mesh");
    assert!(!index.named().names(stone, kinds::MESH), "the old one");
}

/// **A page slot compaction freed and another archetype took is read afresh.**
///
/// The slot held a page naming a mesh; its entity migrates and goes, the
/// compaction drains the page, and a material's archetype takes the slot.
/// What the old page named is not named by the new one.
#[test]
fn a_reused_page_is_read_afresh() {
    let rock = AssetUUID::new_v5("meshes/rock.obj");
    let brick = AssetUUID::new_v5("materials/brick.kmat");
    let slate = AssetUUID::new_v5("materials/slate.kmat");
    let (store, runtime) = (AssetStore::new(), Runtime::default());
    let mut world = World::new();
    let migrating = world.spawn(AssetRef::<Mesh>::Asset(rock));
    let mut index = NamedIndex::default();
    refresh_exact(&mut index, &world, &runtime, &store);

    world.end_run();
    world
        .add_component(migrating, AssetRef::<Box<dyn Material>>::Asset(brick))
        .expect("the material attaches");
    assert!(world.despawn(migrating));
    world.run_compaction(usize::MAX);
    let pages = world.storage.pages.len();
    assert!(
        !world.storage.free_pages.is_empty(),
        "the premise: the drained page's slot is free"
    );
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(slate));
    assert!(
        world.storage.free_pages.is_empty() && world.storage.pages.len() == pages,
        "the premise: the new archetype took the freed slot"
    );

    refresh_exact(&mut index, &world, &runtime, &store);
    assert!(index.named().names(slate, kinds::MATERIAL));
    assert!(
        !index.named().names(rock, kinds::MESH),
        "the old page's mesh"
    );
    assert!(!index.named().names(brick, kinds::MATERIAL), "despawned");
}

/// **A stored value replaced redoes the closure, and reads no page.**
///
/// A named material is stored again naming another texture: that texture is
/// named, the one it named before is not.
#[test]
fn a_stored_value_replaced_redoes_the_closure() {
    let brick = AssetUUID::new_v5("materials/brick.kmat");
    let wall = AssetUUID::new_v5("textures/wall.png");
    let moss = AssetUUID::new_v5("textures/moss.png");
    let (store, runtime) = (AssetStore::new(), Runtime::default());
    store_material(&store, brick, painted(wall));
    let mut world = World::new();
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(brick));
    let mut index = NamedIndex::default();
    refresh_exact(&mut index, &world, &runtime, &store);
    assert!(index.named().names(wall, kinds::TEXTURE), "the premise");

    world.end_run();
    store_material(&store, brick, painted(moss));

    assert_eq!(
        refresh_exact(&mut index, &world, &runtime, &store),
        0,
        "no row was written"
    );
    assert!(index.named().names(moss, kinds::TEXTURE), "the new texture");
    assert!(!index.named().names(wall, kinds::TEXTURE), "the old one");
}

/// **A refresh on another world starts afresh.**
///
/// The two worlds hold the same page with one row each, naming different
/// meshes: the index answers for the world it refreshed on last.
#[test]
fn another_world_starts_afresh() {
    let rock = AssetUUID::new_v5("meshes/rock.obj");
    let stone = AssetUUID::new_v5("meshes/stone.obj");
    let (store, runtime) = (AssetStore::new(), Runtime::default());
    let mut first = World::new();
    first.spawn(AssetRef::<Mesh>::Asset(rock));
    let mut second = World::new();
    second.spawn(AssetRef::<Mesh>::Asset(stone));
    let mut index = NamedIndex::default();
    refresh_exact(&mut index, &first, &runtime, &store);

    refresh_exact(&mut index, &second, &runtime, &store);

    assert!(index.named().names(stone, kinds::MESH));
    assert!(
        !index.named().names(rock, kinds::MESH),
        "the first world's mesh"
    );
}

/// **A script-declared field is kept by page, through a write, a relayout and a domain move.**
///
/// A relayout changes the field's kind: the asset is not named as a sound
/// after it. The domain move puts its rows on other pages.
#[test]
fn declared_fields_are_kept_by_page() {
    let bang = AssetUUID::new_v5("sounds/bang.ogg");
    let boom = AssetUUID::new_v5("sounds/boom.ogg");
    let (store, runtime) = (AssetStore::new(), Runtime::default());
    let mut world = World::new();
    let turret = declare_turret(&mut world, kinds::SOUND);
    let entity = world.spawn(Transform::identity());
    world
        .add_runtime_component(entity, turret, &shooting(bang))
        .expect("`Turret` attaches");
    let mut index = NamedIndex::default();
    refresh_exact(&mut index, &world, &runtime, &store);
    assert!(index.named().names(bang, kinds::SOUND));

    world.end_run();
    world
        .row_mut(entity, turret)
        .expect("the entity holds a turret")
        .set_field(
            0,
            &ScriptValue::Asset(khora_core::script::ScriptAsset::new(
                khora_core::asset::NamedAsset::asset(boom, kinds::SOUND),
            )),
        )
        .expect("the field holds a sound");
    refresh_exact(&mut index, &world, &runtime, &store);
    assert!(index.named().names(boom, kinds::SOUND), "the written field");
    assert!(!index.named().names(bang, kinds::SOUND), "the old value");

    world.end_run();
    world
        .relayout(turret, turret_layout(kinds::TEXTURE))
        .expect("the turret is relaid out");
    refresh_exact(&mut index, &world, &runtime, &store);
    assert!(
        !index.named().names(boom, kinds::SOUND),
        "the field names no sound any more"
    );

    world.end_run();
    world
        .move_component_domain(turret, SemanticDomain::Render)
        .expect("the turret moves");
    refresh_exact(&mut index, &world, &runtime, &store);
}

/// **A stored value replaced among more arrivals than the store keeps redoes the closure.**
///
/// The named material is stored again naming another texture, then more
/// unnamed materials land than the journal keeps: the replacement's arrival
/// is dropped, and only the resync tells the index the store changed.
#[test]
fn a_store_resync_redoes_the_closure() {
    let brick = AssetUUID::new_v5("materials/brick.kmat");
    let wall = AssetUUID::new_v5("textures/wall.png");
    let moss = AssetUUID::new_v5("textures/moss.png");
    let (store, runtime) = (AssetStore::new(), Runtime::default());
    store_material(&store, brick, painted(wall));
    let mut world = World::new();
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(brick));
    let mut index = NamedIndex::default();
    refresh_exact(&mut index, &world, &runtime, &store);
    assert!(index.named().names(wall, kinds::TEXTURE), "the premise");

    world.end_run();
    store_material(&store, brick, painted(moss));
    for n in 0..=crate::assets::ARRIVALS_KEPT {
        let filler = AssetUUID::new_v5(&format!("materials/filler-{n}.kmat"));
        store_material(&store, filler, painted(wall));
    }

    refresh_exact(&mut index, &world, &runtime, &store);
    assert!(index.named().names(moss, kinds::TEXTURE), "the new texture");
    assert!(!index.named().names(wall, kinds::TEXTURE), "the old one");
}

/// **A pin or an unpin is read again by the next refresh, which reads no page for it.**
///
/// One entity names a mesh. A scope pins a material whose stored copy names
/// a texture: the refresh names both, recounting no page. Unpinning the scope
/// releases them the same way. The index answers as the full scan each time.
#[test]
fn pins_are_read_again_by_the_index() {
    let rock = AssetUUID::new_v5("meshes/rock.obj");
    let brick = AssetUUID::new_v5("materials/brick.kmat");
    let wall = AssetUUID::new_v5("textures/wall.png");
    let (store, runtime) = (AssetStore::new(), Runtime::default());
    store_material(&store, brick, painted(wall));
    let mut world = World::new();
    world.spawn(AssetRef::<Mesh>::Asset(rock));
    let mut index = NamedIndex::default();
    refresh_exact(&mut index, &world, &runtime, &store);
    let pins = store.ledger::<AssetPins>();

    world.end_run();
    pins.pin("level", NamedAsset::asset(brick, kinds::MATERIAL));
    assert_eq!(
        refresh_exact(&mut index, &world, &runtime, &store),
        0,
        "a pin reads no page"
    );
    assert!(
        index.named().names(brick, kinds::MATERIAL),
        "the pinned material"
    );
    assert!(
        index.named().names(wall, kinds::TEXTURE),
        "the texture the pinned material names"
    );

    world.end_run();
    pins.unpin("level");
    assert_eq!(
        refresh_exact(&mut index, &world, &runtime, &store),
        0,
        "an unpin reads no page"
    );
    assert!(
        !index.named().names(brick, kinds::MATERIAL),
        "the material is released"
    );
    assert!(
        !index.named().names(wall, kinds::TEXTURE),
        "and the texture only it named"
    );
    assert!(
        index.named().names(rock, kinds::MESH),
        "the entity's mesh stays"
    );
}

/// **A pin and a declared field naming one asset each keep it named.**
///
/// Neither names it by a registered holder, so both count one root. A
/// script's component and a scope name one sound: unpinning leaves it named
/// by the field, despawning the field's row leaves it named by the pin, and
/// it goes once neither names it.
#[test]
fn a_pin_and_a_declared_field_name_one_asset_apart() {
    let shot = AssetUUID::new_v5("sounds/shot.ogg");
    let (store, runtime) = (AssetStore::new(), Runtime::default());
    let mut world = World::new();
    let turret = declare_turret(&mut world, kinds::SOUND);
    let gunner = world.spawn(Transform::identity());
    world
        .add_runtime_component(gunner, turret, &shooting(shot))
        .expect("`Turret` attaches");
    let pins = store.ledger::<AssetPins>();
    pins.pin("level", NamedAsset::asset(shot, kinds::SOUND));
    let mut index = NamedIndex::default();
    refresh_exact(&mut index, &world, &runtime, &store);

    world.end_run();
    pins.unpin("level");
    refresh_exact(&mut index, &world, &runtime, &store);
    assert!(
        index.named().names(shot, kinds::SOUND),
        "unpinned, the field still names it"
    );

    world.end_run();
    pins.pin("level", NamedAsset::asset(shot, kinds::SOUND));
    refresh_exact(&mut index, &world, &runtime, &store);
    world.end_run();
    assert!(world.despawn(gunner), "the field's row is despawned");
    refresh_exact(&mut index, &world, &runtime, &store);
    assert!(
        index.named().names(shot, kinds::SOUND),
        "its row despawned, the pin still names it"
    );

    world.end_run();
    pins.unpin("level");
    refresh_exact(&mut index, &world, &runtime, &store);
    assert!(
        !index.named().names(shot, kinds::SOUND),
        "named by neither, it goes"
    );
}
