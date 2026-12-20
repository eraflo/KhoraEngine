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

//! A Rust component's references at depth — a list's item, a map's value —
//! and on a prefab instance: the walker draws each as a slot, writes a drop
//! at its own path, and keeps the override marks of the rows it draws.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use khora_sdk::editor_ui::{AssetEntry, EditorState, UiTheme};
use khora_sdk::khora_core::asset::{AssetKind, AssetUUID, ProceduralMesh, ProceduralMeshKind};
use khora_sdk::khora_core::renderer::api::gpu_scene::Mesh;
use khora_sdk::khora_data::ecs::AssetRef;
use khora_sdk::khora_data::scene::schema::{AssetPath, AssetStep};
use khora_sdk::prelude::ecs::{EntityId, Name};
use khora_sdk::GameWorld;
use serde_json::{json, Value};

use super::super::super::asset_slots::AssetSlots;
use super::super::super::tabs::{InspectorTab, InspectorTabContext, PropertiesTab};
use super::super::super::walker::{render_value_marked, FieldAction, Marks};
use super::super::{SlotContext, SlotMemory};
use super::rendering::{Input, Spy};
use crate::commands::CommandHistory;
use crate::drag_payload::pack_asset_drag;
use crate::ops::extract_inspected;
use crate::tests::requests::reveals;

/// The epoch the project's asset list was read at.
const EPOCH: u64 = 5;

/// Where each asset of [`project`] sits in it.
const BRICK: usize = 0;
const CRATE: usize = 1;
const SERIF: usize = 2;

/// An entry of the asset browser for the file at `path`, of the kind named `kind`.
fn entry(path: &str, kind: &str) -> AssetEntry {
    AssetEntry {
        name: path.rsplit('/').next().unwrap_or(path).to_owned(),
        kind: AssetKind::named(kind).expect("a registered kind"),
        source_path: path.to_owned(),
        uuid: AssetUUID::new_v5(path),
        container: None,
    }
}

/// A project's assets: a texture, a mesh and a font.
fn project() -> Vec<AssetEntry> {
    vec![
        entry("textures/brick.png", "texture"),
        entry("meshes/crate.obj", "mesh"),
        entry("fonts/serif.ttf", "font"),
    ]
}

/// The identity of the asset at `at` in [`project`].
fn uuid(at: usize) -> AssetUUID {
    project()[at].uuid
}

/// The JSON form of a reference to the project asset `uuid`.
fn asset_json(uuid: AssetUUID) -> Value {
    json!({ "Asset": serde_json::to_value(uuid).expect("a uuid is JSON") })
}

/// The JSON form of a reference to the value made in code `uuid`.
fn made_json(uuid: AssetUUID) -> Value {
    json!({ "Made": serde_json::to_value(uuid).expect("a uuid is JSON") })
}

/// The path `steps`, naming an asset of the kind named `kind`.
fn path(steps: &[AssetStep], kind: &str) -> AssetPath {
    AssetPath {
        steps: steps.to_vec(),
        kind: AssetKind::named(kind).expect("a registered kind"),
    }
}

/// A drag of the asset at `at` in [`project`], released on the first slot
/// that takes it.
fn dropping(at: usize) -> Input {
    let payload = pack_asset_drag(at as u32, EPOCH);
    Input {
        dragging: true,
        hover: Some(payload),
        drop: Some(payload),
        pointer_on: true,
        ..Input::default()
    }
}

/// Every context menu open, the author clicking "Revert to prefab".
fn reverting() -> Input {
    Input {
        context_menu_open: true,
        clicks: vec!["Revert to prefab".to_owned()],
        ..Input::default()
    }
}

/// What one walk of a component's JSON did.
struct Walked {
    ui: Spy,
    changed: bool,
    actions: Vec<FieldAction>,
}

impl Walked {
    /// The texts the walk painted, without their colours.
    fn texts(&self) -> Vec<String> {
        self.ui.texts().into_iter().map(|(text, _)| text).collect()
    }

    /// Asserts the walk drew no reference as the read-only one-key enum.
    fn assert_no_variant_label(&self) {
        let texts = self.texts();
        assert!(
            !texts.iter().any(|text| text.starts_with("Variant:")),
            "a reference is drawn as a one-key enum: {texts:?}"
        );
    }
}

/// Walks `value`, a component holding references at `paths` whose fields at
/// `overridden` differ from its prefab, the pointer bringing `input`.
fn walk(
    value: &mut Value,
    paths: &[AssetPath],
    overridden: &[Vec<String>],
    input: Input,
) -> Walked {
    let theme = UiTheme::default();
    let assets = project();
    let memory = RefCell::new(SlotMemory::default());
    let slots = AssetSlots {
        paths,
        cx: SlotContext {
            theme: &theme,
            id: "component.1.Test".to_owned(),
            tooltip: None,
            assets: &assets,
            asset_epoch: EPOCH,
            memory: Some(&memory),
        },
    };
    let mut marks = Marks::new(overridden).with_asset_slots(&slots);
    let mut ui = Spy::with(input);
    let changed = render_value_marked(&mut ui, value, &theme, &mut marks);
    Walked {
        ui,
        changed,
        actions: std::mem::take(&mut marks.actions),
    }
}

/// The JSON path `keys`.
fn keys(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|key| (*key).to_owned()).collect()
}

/// The inspector's JSON of an entity's procedural sphere mesh.
fn local_sphere_json() -> Value {
    let sphere = ProceduralMesh::new(ProceduralMeshKind::Sphere, [0.5, 16.0, 8.0, 0.0]);
    let mut world = GameWorld::new();
    let entity = world.spawn((AssetRef::<Mesh>::Local(sphere), Name::new("Ball")));
    inventory::iter::<khora_sdk::ComponentRegistration>
        .into_iter()
        .find(|registration| registration.type_name == "AssetRef<Mesh>")
        .and_then(|registration| (registration.to_json)(world.inner_world(), entity))
        .expect("a mesh reference has an inspector form")
}

/// One frame of the Properties tab over the only entity of `world`, the
/// picker's query standing at `query`, the pointer bringing `input`: the
/// state the frame left.
fn card_frame(world: &GameWorld, entity: EntityId, query: &str, input: Input) -> EditorState {
    let mut state = EditorState {
        asset_entries: project(),
        asset_epoch: EPOCH,
        asset_picker_query: query.to_owned(),
        ..EditorState::default()
    };
    state.select(entity);
    extract_inspected(world, &mut state);
    let inspected = state
        .inspected
        .clone()
        .expect("the selected entity is inspected");
    let state = Arc::new(Mutex::new(state));
    let history = Arc::new(Mutex::new(CommandHistory::default()));
    let theme = UiTheme::default();
    let mut ui = Spy::with(input);
    {
        let mut ctx = InspectorTabContext {
            state: &state,
            history: &history,
            theme: &theme,
            entity,
            inspected: &inspected,
        };
        PropertiesTab.render(&mut ui, [0.0, 0.0, 300.0, 600.0], &mut ctx);
    }
    Arc::try_unwrap(state)
        .unwrap_or_else(|_| panic!("the frame keeps no hold on the state"))
        .into_inner()
        .expect("the state's lock is not poisoned")
}

// ─── On a component's card ──────────────────────────────────────────────────

/// **Reveal on a Rust slot asks the browser to show the asset**, and the
/// picker's query outlives the card's frame.
#[test]
fn reveal_on_a_rust_slot_queues_the_asset_and_keeps_the_query() {
    let mut world = GameWorld::new();
    let entity = world.spawn((AssetRef::<Mesh>::Asset(uuid(CRATE)), Name::new("Box")));
    let state = card_frame(
        &world,
        entity,
        "cra",
        Input {
            context_menu_open: true,
            clicks: vec!["Reveal in Assets".to_owned()],
            ..Input::default()
        },
    );
    assert_eq!(reveals(&state), ["meshes/crate.obj"]);
    assert_eq!(state.asset_picker_query, "cra", "the query is given back");
}

// ─── References at depth ────────────────────────────────────────────────────

/// **An item of a list of references is a slot**, reached through a struct
/// of one field: a drop lands on the item that takes it and leaves the other
/// as it was.
#[test]
fn a_drop_on_a_list_items_slot_writes_that_item() {
    let made = AssetUUID::new_v5("a face made in a test");
    let mut value = json!({ "placard": { "faces": [made_json(made), null] } });
    let paths = [path(
        &[
            AssetStep::Field("placard"),
            AssetStep::Field("faces"),
            AssetStep::Item,
            AssetStep::Some,
        ],
        "font",
    )];
    let walked = walk(&mut value, &paths, &[], dropping(SERIF));
    walked.assert_no_variant_label();
    assert!(
        walked.texts().iter().any(|text| text == "made in code"),
        "the first item is a made value's chip: {:?}",
        walked.texts()
    );
    assert!(walked.changed, "the drop is an edit");
    assert_eq!(
        value["placard"]["faces"],
        json!([made_json(made), asset_json(uuid(SERIF))]),
        "the font lands on the second item only"
    );
}

/// **A map's value is a slot**: a map of one entry is not read as a one-key
/// enum, and its value names its asset.
#[test]
fn a_map_value_reference_is_a_slot() {
    let mut value = json!({ "fonts": { "latin": asset_json(uuid(SERIF)) } });
    let paths = [path(&[AssetStep::Field("fonts"), AssetStep::Value], "font")];
    let walked = walk(&mut value, &paths, &[], Input::default());
    walked.assert_no_variant_label();
    assert!(
        walked.texts().iter().any(|text| text.contains("serif")),
        "the slot names the font: {:?}",
        walked.texts()
    );
    assert!(!walked.changed, "showing the slot writes nothing");
}

/// A local reference is replaced by a project asset dropped on its slot.
#[test]
fn a_drop_on_a_local_rust_reference_replaces_it_with_the_asset() {
    let mut value = local_sphere_json();
    let paths = [path(&[], "mesh")];
    let walked = walk(&mut value, &paths, &[], dropping(CRATE));
    assert!(walked.changed, "the drop is an edit");
    assert_eq!(value, asset_json(uuid(CRATE)));
}

// ─── On a prefab instance ───────────────────────────────────────────────────

/// **A reference field overriding its prefab keeps its row's marks**: its
/// slot's row offers to revert the field.
#[test]
fn a_rust_reference_field_overriding_its_prefab_marks_its_slot() {
    let mut value = json!({ "texture": asset_json(uuid(BRICK)) });
    let paths = [path(
        &[AssetStep::Field("texture"), AssetStep::Some],
        "texture",
    )];
    let walked = walk(
        &mut value,
        &paths,
        &[keys(&["texture", "Asset"])],
        reverting(),
    );
    assert_eq!(walked.actions, [FieldAction::Revert(keys(&["texture"]))]);
}

/// **A component that is a reference, overriding its prefab, keeps the mark
/// of its row**: the slot drawn in place of the variant's rows still offers
/// to revert what differs, as the uuid's row did before it was a slot.
#[test]
fn a_whole_component_reference_overriding_its_prefab_marks_its_slot() {
    let mut value = asset_json(uuid(CRATE));
    let paths = [path(&[], "mesh")];
    let walked = walk(&mut value, &paths, &[keys(&["Asset"])], reverting());
    assert!(
        walked
            .actions
            .iter()
            .any(|action| matches!(action, FieldAction::Revert(_))),
        "the overridden mesh's slot offers no revert: {:?}",
        walked.actions
    );
}

/// The rows of a local reference's payload, walked below its slot, keep the
/// marks of the fields they show.
#[test]
fn a_local_references_payload_rows_keep_their_override_marks() {
    let mut value = local_sphere_json();
    let (variant, payload) = value
        .as_object()
        .and_then(|form| form.iter().next())
        .map(|(variant, payload)| (variant.clone(), payload.clone()))
        .expect("a local reference is one key, its form");
    let field = payload
        .as_object()
        .and_then(|fields| fields.keys().next().cloned())
        .expect("a procedural mesh has fields");
    let paths = [path(&[], "mesh")];
    let overridden = [keys(&[&variant, &field])];
    let walked = walk(&mut value, &paths, &overridden, reverting());
    assert!(
        walked
            .actions
            .contains(&FieldAction::Revert(keys(&[&variant, &field]))),
        "the payload's `{field}` row offers its revert: {:?}",
        walked.actions
    );
}
