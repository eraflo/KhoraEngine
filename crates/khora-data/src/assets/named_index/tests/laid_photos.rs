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
//! What the photos of the sheets laid on a world name stays named, by the holders that
//! name it there, until each sheet is pressed.

use super::matches_the_scan::Sequence;
use super::*;
use crate::assets::AssetReferenceRegistration;

/// The name of each registered holder of references.
fn holders() -> Vec<&'static str> {
    let holders = AssetReferenceRegistration::holders();
    holders.map(|registration| registration.holder).collect()
}

/// Returns whether any holder of `index`'s set names `uuid` as a mesh.
fn mesh_is_held(index: &NamedIndex, uuid: AssetUUID) -> bool {
    index.named().named_by(&holders(), uuid, kinds::MESH)
}

/// **An asset only a photo names is named**, a file's and one made in code, by the holder
/// that names it there.
///
/// The entities naming both go over the sheet; a wipe brings them back, and the assets
/// were named throughout.
#[test]
fn an_asset_only_a_photo_names_is_kept() {
    let rock = AssetUUID::new_v5("meshes/rock.obj");
    let made = AssetUUID::new_v5("made rock");
    let (store, runtime) = (AssetStore::new(), Runtime::default());
    let mut world = World::new();
    let from_file = world.spawn(AssetRef::<Mesh>::Asset(rock));
    let from_code = world.spawn(AssetRef::<Mesh>::Made(made));
    let mut index = NamedIndex::default();
    refresh_exact(&mut index, &world, &runtime, &store);
    world.lay_sheet();
    refresh_exact(&mut index, &world, &runtime, &store);

    world.end_run();
    assert!(world.despawn(from_file));
    assert!(world.despawn(from_code));
    for time in ["destroyed", "wiped"] {
        refresh_exact(&mut index, &world, &runtime, &store);
        let named = index.named();
        assert!(named.names(rock, kinds::MESH), "{time}: the file's");
        assert!(named.names_made(made, kinds::MESH), "{time}: the made one");
        assert!(!named.names_made(rock, kinds::MESH), "{time}");
        assert!(mesh_is_held(&index, rock), "{time}: by its holder");
        assert!(mesh_is_held(&index, made), "{time}: by its holder");
        assert!(!named.pinned(rock, kinds::MESH), "{time}: no pin");
        world.end_run();
        world.wipe_sheet().expect("a sheet is laid");
    }
    assert!(world.contains(from_file) && world.contains(from_code));
}

/// **Pressed, what the photo alone named sleeps**; what the world names stays.
#[test]
fn pressed_it_sleeps() {
    let rock = AssetUUID::new_v5("meshes/rock.obj");
    let stone = AssetUUID::new_v5("meshes/stone.obj");
    let slate = AssetUUID::new_v5("meshes/slate.obj");
    let (store, runtime) = (AssetStore::new(), Runtime::default());
    let mut world = World::new();
    let leaving = world.spawn(AssetRef::<Mesh>::Asset(rock));
    let written = world.spawn(AssetRef::<Mesh>::Asset(stone));
    let mut index = NamedIndex::default();
    world.lay_sheet();
    world.end_run();
    assert!(world.despawn(leaving));
    *world.get_mut::<AssetRef<Mesh>>(written).expect("held") = AssetRef::Asset(slate);
    refresh_exact(&mut index, &world, &runtime, &store);
    for uuid in [rock, stone, slate] {
        assert!(index.named().names(uuid, kinds::MESH), "the premise");
    }

    world.press_sheet().expect("a sheet is laid");
    refresh_exact(&mut index, &world, &runtime, &store);

    for uuid in [rock, stone] {
        assert!(!index.named().names(uuid, kinds::MESH), "{uuid:?}");
        assert!(!mesh_is_held(&index, uuid), "{uuid:?}");
    }
    assert!(index.named().names(slate, kinds::MESH), "the world's own");
}

/// **What a photo names is followed**: the texture of a material it alone names, and what a
/// script's field holds.
#[test]
fn what_a_photo_names_names_its_own_in_turn() {
    let brick = AssetUUID::new_v5("materials/brick.kmat");
    let wall = AssetUUID::new_v5("textures/wall.png");
    let moss = AssetUUID::new_v5("textures/moss.png");
    let bang = AssetUUID::new_v5("sounds/bang.ogg");
    let (store, runtime) = (AssetStore::new(), Runtime::default());
    store_material(&store, brick, painted(wall));
    let mut world = World::new();
    let turret = declare_turret(&mut world, kinds::SOUND);
    let entity = world.spawn(AssetRef::<Box<dyn Material>>::Asset(brick));
    let attached = world.add_runtime_component(entity, turret, &shooting(bang));
    attached.expect("`Turret` attaches");
    let mut index = NamedIndex::default();
    world.lay_sheet();
    world.end_run();
    assert!(world.despawn(entity));

    refresh_exact(&mut index, &world, &runtime, &store);
    assert!(index.named().names(wall, kinds::TEXTURE));
    assert!(index.named().names(bang, kinds::SOUND), "a script's field");
    // Stored again, it names another.
    store_material(&store, brick, painted(moss));
    refresh_exact(&mut index, &world, &runtime, &store);
    assert!(index.named().names(moss, kinds::TEXTURE));
    assert!(!index.named().names(wall, kinds::TEXTURE));
}

/// **A page the index has read is not read again for the photo.**
#[test]
fn laying_and_pressing_a_sheet_reads_no_page_again() {
    let rock = AssetUUID::new_v5("meshes/rock.obj");
    let brick = AssetUUID::new_v5("materials/brick.kmat");
    let (store, runtime) = (AssetStore::new(), Runtime::default());
    let mut world = World::new();
    let leaving = world.spawn(AssetRef::<Mesh>::Asset(rock));
    world.spawn(AssetRef::<Mesh>::Asset(rock));
    world.spawn(AssetRef::<Box<dyn Material>>::Asset(brick));
    let mut index = NamedIndex::default();
    let first = refresh_exact(&mut index, &world, &runtime, &store);
    assert_eq!(first, 2, "the premise: two pages name an asset");
    world.end_run();

    world.lay_sheet();
    let laid = refresh_exact(&mut index, &world, &runtime, &store);
    assert_eq!(laid, 0, "the photo's pages are those already read");
    world.end_run();
    assert!(world.despawn(leaving));
    let moved = refresh_exact(&mut index, &world, &runtime, &store);
    assert_eq!(moved, 1, "the world's page that moved, not the photo's");
    world.press_sheet().expect("a sheet is laid");
    let pressed = refresh_exact(&mut index, &world, &runtime, &store);
    assert_eq!(pressed, 0, "pressing moves no row");
}

/// **Each photo counts**: named by the older alone, an asset stays until that one is pressed.
#[test]
fn an_asset_of_the_older_of_two_photos_stays_until_it_is_pressed() {
    let rock = AssetUUID::new_v5("meshes/rock.obj");
    let (store, runtime) = (AssetStore::new(), Runtime::default());
    let mut world = World::new();
    let leaving = world.spawn(AssetRef::<Mesh>::Asset(rock));
    let mut index = NamedIndex::default();
    world.lay_sheet();
    world.end_run();
    assert!(world.despawn(leaving));
    world.lay_sheet();

    refresh_exact(&mut index, &world, &runtime, &store);
    assert!(index.named().names(rock, kinds::MESH), "both laid");
    world.press_sheet().expect("the newer");
    refresh_exact(&mut index, &world, &runtime, &store);
    assert!(index.named().names(rock, kinds::MESH), "the older holds it");
    world.press_sheet().expect("the older");
    refresh_exact(&mut index, &world, &runtime, &store);
    assert!(!index.named().names(rock, kinds::MESH));
}

/// Fails unless `sequence`'s index names what its world alone and each laid photo alone
/// name, by the same holders, and nothing else.
#[track_caller]
fn assert_names_the_world_and_its_photos(sequence: &mut Sequence, context: &str) {
    // A photo has no sheet laid: a scan of one reads one moment.
    let alone = sequence.world.photo();
    let moments = sequence.world.laid_sheets().map(|(_, photo)| photo);
    let scans: Vec<NamedSet> = std::iter::once(&alone)
        .chain(moments)
        .map(|moment| NamedSet::scan(moment, &sequence.runtime, &sequence.store))
        .collect();
    let named = sequence.index.named();
    let pools = &sequence.pools;
    let every = [
        (kinds::MESH, pools.meshes.as_slice()),
        (kinds::MATERIAL, &pools.materials),
        (kinds::TEXTURE, &pools.textures),
        (kinds::SOUND, &pools.sounds),
    ];
    for (kind, uuids) in every {
        for &uuid in uuids {
            let any = |asked: &dyn Fn(&NamedSet) -> bool| scans.iter().any(asked);
            let context = format!("{context}: {uuid:?}, {kind:?}");
            let names = any(&|set| set.names(uuid, kind));
            assert_eq!(named.names(uuid, kind), names, "{context}");
            let made = any(&|set| set.names_made(uuid, kind));
            assert_eq!(named.names_made(uuid, kind), made, "{context}, made");
            for holder in holders() {
                let held = any(&|set| set.named_by(&[holder], uuid, kind));
                let answer = named.named_by(&[holder], uuid, kind);
                assert_eq!(answer, held, "{context}, by `{holder}`");
            }
        }
    }
}

/// **The index equals the full scan with sheets laid, wiped and pressed among the edits**,
/// and both name what the world and each photo name.
#[test]
fn the_index_matches_the_scan_with_sheets_laid_at_random() {
    for seed in 1..=12u64 {
        let mut sequence = Sequence::new(seed);
        for step in 0..80 {
            sequence.world.end_run();
            let laid = sequence.world.laid_sheets().count();
            let edit = match sequence.rng.below(12) {
                0 | 1 if laid < 3 => {
                    sequence.world.lay_sheet();
                    "lay a sheet"
                }
                2 if laid > 0 => {
                    sequence.world.wipe_sheet().expect("a sheet is laid");
                    sequence.entities = sequence.world.iter_entities().collect();
                    "wipe the sheet"
                }
                3 if laid > 0 => {
                    sequence.world.press_sheet().expect("a sheet is laid");
                    "press the sheet"
                }
                _ => sequence.edit(),
            };
            let context = format!("seed {seed}, step {step} ({edit})");
            let Sequence {
                index,
                world,
                runtime,
                store,
                ..
            } = &mut sequence;
            index.refresh(world, runtime, store);
            let scan = NamedSet::scan(world, runtime, store);
            assert_eq!(*index.named(), scan, "{context}: against the full scan");
            assert_names_the_world_and_its_photos(&mut sequence, &context);
        }
    }
}
