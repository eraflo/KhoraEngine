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

//! An asset dropped onto the hierarchy queues a placement or an assignment,
//! as its kind says, naming the asset by its identity — a file for itself, a
//! part of a file for itself.

use khora_sdk::editor_ui::{AssetEntry, EditorState};
use khora_sdk::khora_core::asset::AssetUUID;
use khora_sdk::prelude::ecs::EntityId;

use super::drop::dispatch_asset_drop;
use crate::tests::gltf_fixture::{file_entry, part_entry};
use crate::tests::requests::{assignments, placements, prefab_spawns};

const SHIP: &str = "models/ship.glb";
const CRATE: &str = "models/crate.obj";
const TURRET: &str = "prefabs/turret.kprefab";

/// The browser's list for a project holding a `.glb` (the file and its
/// parts), an OBJ and a `.kprefab`.
fn entries() -> Vec<AssetEntry> {
    vec![
        file_entry(SHIP, "mesh"),
        part_entry(SHIP, "scene", "prefab"),
        part_entry(SHIP, "scene0", "prefab"),
        part_entry(SHIP, "mesh0/prim0", "mesh"),
        part_entry(SHIP, "mesh1/prim0", "mesh"),
        part_entry(SHIP, "material0", "material"),
        part_entry(SHIP, "material1", "material"),
        part_entry(SHIP, "texture0", "texture"),
        file_entry(CRATE, "mesh"),
        file_entry(TURRET, "prefab"),
    ]
}

fn row() -> EntityId {
    EntityId {
        index: 4,
        generation: 1,
    }
}

/// The editor state listing `entries`.
fn state_with(entries: Vec<AssetEntry>) -> EditorState {
    EditorState {
        asset_entries: entries,
        asset_epoch: 1,
        ..EditorState::default()
    }
}

/// Where `entries` lists the asset `uuid`.
fn index_of(state: &EditorState, uuid: AssetUUID) -> usize {
    state
        .asset_entries
        .iter()
        .position(|entry| entry.uuid == uuid)
        .expect("the asset is listed")
}

fn ship() -> AssetUUID {
    AssetUUID::new_v5(SHIP)
}

fn part(label: &str) -> AssetUUID {
    AssetUUID::sub_asset(ship(), label)
}

/// The point a hierarchy drop places at: a tree has no 3D drop point.
const ORIGIN: [f32; 3] = [0.0, 0.0, 0.0];

/// **A glTF file dropped onto the hierarchy is placed by its own identity**,
/// at the root: placing it instantiates its default scene.
#[test]
fn a_gltf_file_dropped_on_the_hierarchy_is_placed_at_the_root() {
    let mut state = state_with(entries());
    let idx = index_of(&state, ship());

    dispatch_asset_drop(&mut state, idx, None);

    assert_eq!(placements(&state), [(ship(), ORIGIN, None)]);
    assert!(prefab_spawns(&state).is_empty(), "no spawn of a part");
}

/// A glTF file dropped onto a row is placed under that row.
#[test]
fn a_gltf_file_dropped_on_a_row_is_placed_under_it() {
    let mut state = state_with(entries());
    let idx = index_of(&state, ship());

    dispatch_asset_drop(&mut state, idx, Some(row()));

    assert_eq!(placements(&state), [(ship(), ORIGIN, Some(row()))]);
}

/// A glTF file whose scene the index does not list — its parts could not be
/// read — is still placed, by its own identity.
#[test]
fn a_gltf_file_without_its_scene_listed_is_placed_by_its_identity() {
    let mut state = state_with(vec![file_entry(SHIP, "mesh")]);

    dispatch_asset_drop(&mut state, 0, None);

    assert_eq!(placements(&state), [(ship(), ORIGIN, None)]);
    assert!(prefab_spawns(&state).is_empty());
}

/// **An OBJ dropped onto a row is placed under it**, by its own identity.
#[test]
fn an_obj_dropped_on_the_hierarchy_is_placed_by_its_identity() {
    let mut state = state_with(entries());
    let crate_mesh = AssetUUID::new_v5(CRATE);
    let idx = index_of(&state, crate_mesh);

    dispatch_asset_drop(&mut state, idx, Some(row()));

    assert_eq!(placements(&state), [(crate_mesh, ORIGIN, Some(row()))]);
    assert!(prefab_spawns(&state).is_empty());
}

/// **A mesh part of a file is placed as that mesh**, by its own identity.
#[test]
fn a_mesh_part_dropped_on_the_hierarchy_is_placed_by_its_identity() {
    let mut state = state_with(entries());
    let idx = index_of(&state, part("mesh1/prim0"));

    dispatch_asset_drop(&mut state, idx, None);

    assert_eq!(placements(&state), [(part("mesh1/prim0"), ORIGIN, None)]);
    assert!(prefab_spawns(&state).is_empty());
}

/// A scene part of a file is placed as that scene.
#[test]
fn a_scene_part_dropped_on_the_hierarchy_is_placed_by_its_identity() {
    let mut state = state_with(entries());
    let idx = index_of(&state, part("scene0"));

    dispatch_asset_drop(&mut state, idx, None);

    assert_eq!(placements(&state), [(part("scene0"), ORIGIN, None)]);
}

/// A `.kprefab` dropped onto a row is placed under it, by its own identity.
#[test]
fn a_prefab_file_dropped_on_a_row_is_placed_under_it() {
    let mut state = state_with(entries());
    let turret = AssetUUID::new_v5(TURRET);
    let idx = index_of(&state, turret);

    dispatch_asset_drop(&mut state, idx, Some(row()));

    assert_eq!(placements(&state), [(turret, ORIGIN, Some(row()))]);
}

/// **A material part dropped on a row is assigned to that row's entity**,
/// by its own identity.
#[test]
fn a_material_part_dropped_on_a_row_is_assigned_to_it() {
    let mut state = state_with(entries());
    let idx = index_of(&state, part("material1"));

    dispatch_asset_drop(&mut state, idx, Some(row()));

    assert_eq!(assignments(&state), [(part("material1"), row())]);
    assert!(placements(&state).is_empty(), "a material places nothing");
}

/// A texture part dropped on empty space is assigned to the selection.
#[test]
fn a_texture_part_dropped_beside_the_rows_is_assigned_to_the_selection() {
    let mut state = state_with(entries());
    let selected = EntityId {
        index: 9,
        generation: 2,
    };
    state.select(selected);
    let idx = index_of(&state, part("texture0"));

    dispatch_asset_drop(&mut state, idx, None);

    assert_eq!(assignments(&state), [(part("texture0"), selected)]);
}

/// **A sound dropped on a row queues nothing**: its kind neither places nor
/// assigns.
#[test]
fn a_sound_dropped_on_a_row_queues_nothing() {
    let mut state = state_with(vec![file_entry("sounds/beep.wav", "sound")]);

    dispatch_asset_drop(&mut state, 0, Some(row()));

    assert!(
        state.requests.is_empty(),
        "a sound queued {:?}",
        state.requests
    );
}
