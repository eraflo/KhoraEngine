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

//! A Rust component's asset reference — a field `Option<AssetRef<A>>`, or a
//! component that is an `AssetRef<A>` — drawn on its card as the script
//! slot is: what it says for each form of reference, and what a pick, a drop
//! or its menu writes back.

use std::sync::{Arc, Mutex};

use khora_sdk::editor_ui::{AssetEntry, EditorState, PropertyEdit, UiTheme};
use khora_sdk::khora_core::asset::{AssetUUID, ProceduralMesh, ProceduralMeshKind};
use khora_sdk::khora_core::renderer::api::gpu_scene::Mesh;
use khora_sdk::khora_data::ecs::AssetRef;
use khora_sdk::khora_data::ui::{UiImage, UiText};
use khora_sdk::prelude::ecs::{AudioSource, EntityId, Name};
use khora_sdk::GameWorld;
use serde_json::{json, Value};

use super::rendering::{Input, Spy};
use crate::commands::CommandHistory;
use crate::drag_payload::pack_asset_drag;
use crate::ops::{apply_edits, extract_inspected};
use crate::widgets::inspector::tabs::{InspectorTab, InspectorTabContext, PropertiesTab};

/// The epoch the project's asset list was read at.
const EPOCH: u64 = 11;

/// Where each asset of [`project`] sits in it.
const BRICK: usize = 0;
const MOSS: usize = 1;
const CRATE: usize = 2;
const BARREL: usize = 3;
const ALARM: usize = 4;
const SERIF: usize = 5;

/// An entry of the asset browser for the file at `path`, of the kind named `kind`.
fn entry(path: &str, kind: &str) -> AssetEntry {
    AssetEntry {
        name: path.rsplit('/').next().unwrap_or(path).to_owned(),
        kind: khora_sdk::khora_core::asset::AssetKind::named(kind).expect("a registered kind"),
        source_path: path.to_owned(),
        uuid: AssetUUID::new_v5(path),
        container: None,
    }
}

/// A project's assets, in the order the browser lists them: two textures,
/// two meshes, a sound and a font.
fn project() -> Vec<AssetEntry> {
    vec![
        entry("textures/brick.png", "texture"),
        entry("textures/moss.png", "texture"),
        entry("meshes/crate.obj", "mesh"),
        entry("meshes/barrel.obj", "mesh"),
        entry("sounds/alarm.wav", "sound"),
        entry("fonts/serif.ttf", "font"),
    ]
}

/// The identity of the asset at `at` in [`project`].
fn uuid(at: usize) -> AssetUUID {
    project()[at].uuid
}

/// A drag of the asset at `at` in [`project`], started at [`EPOCH`].
fn dragged(at: usize) -> u64 {
    pack_asset_drag(at as u32, EPOCH)
}

/// The author clicks every button whose text holds one of `texts`.
fn clicking(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|text| (*text).to_owned()).collect()
}

/// The pointer on every region drawn, dragging nothing.
fn pointing() -> Input {
    Input {
        pointer_on: true,
        ..Input::default()
    }
}

/// A drag of `payload`, held over every region drawn.
fn hovering(payload: u64) -> Input {
    Input {
        dragging: true,
        hover: Some(payload),
        pointer_on: true,
        ..Input::default()
    }
}

/// A drag of `payload` over the region drawn, released there.
fn dropping(payload: u64) -> Input {
    Input {
        drop: Some(payload),
        ..hovering(payload)
    }
}

/// A world holding one entity, named "Sign", with `component`.
fn world_with<C: khora_sdk::prelude::ecs::Component>(component: C) -> (GameWorld, EntityId) {
    let mut world = GameWorld::new();
    let entity = world.spawn((component, Name::new("Sign")));
    (world, entity)
}

/// One frame of the Properties tab over `entity`, selected in a project
/// holding [`project`], the pointer bringing `input`: the builder, and the
/// state the frame left, its edits queued.
fn frame(world: &GameWorld, entity: EntityId, input: Input) -> (Spy, EditorState) {
    let mut state = EditorState {
        asset_entries: project(),
        asset_epoch: EPOCH,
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
    let state = Arc::try_unwrap(state)
        .unwrap_or_else(|_| panic!("the frame keeps no hold on the state"))
        .into_inner()
        .expect("the state's lock is not poisoned");
    (ui, state)
}

/// The values the frame queued for the component `type_name` of `entity`,
/// oldest first.
fn written(state: &EditorState, entity: EntityId, type_name: &str) -> Vec<Value> {
    state
        .pending_edits
        .iter()
        .filter_map(|edit| match edit {
            PropertyEdit::SetComponentJson {
                entity: edited,
                type_name: name,
                value,
            } if *edited == entity && name == type_name => Some(value.clone()),
            _ => None,
        })
        .collect()
}

/// The JSON form of a reference to the project asset `uuid`.
fn asset_json(uuid: AssetUUID) -> Value {
    json!({ "Asset": serde_json::to_value(uuid).expect("a uuid is JSON") })
}

/// The texts the frame painted, without their colours.
fn texts_of(ui: &Spy) -> Vec<String> {
    ui.texts().into_iter().map(|(text, _)| text).collect()
}

/// Asserts the frame drew the reference as a slot, not as the walker's
/// read-only enum label.
fn assert_no_variant_label(ui: &Spy) {
    let texts = texts_of(ui);
    assert!(
        !texts.iter().any(|text| text.starts_with("Variant:")),
        "the reference is drawn as a one-key enum: {texts:?}"
    );
}

/// A UI image showing the texture at `at` of [`project`].
fn image_of(at: usize) -> UiImage {
    UiImage {
        texture: Some(AssetRef::Asset(uuid(at))),
    }
}

// ─── What the slot says ─────────────────────────────────────────────────────

/// **A Rust asset field shows the slot**: a UI image's texture reads as the
/// asset's name, not as `Variant: Asset` above its raw uuid.
#[test]
fn a_rust_asset_field_shows_the_slot() {
    let (world, entity) = world_with(image_of(BRICK));
    let (ui, state) = frame(&world, entity, Input::default());
    let texts = texts_of(&ui);
    assert!(
        texts.iter().any(|text| text == "UiImage"),
        "the image's card is drawn: {texts:?}"
    );
    assert!(
        texts.iter().any(|text| text.contains("brick")),
        "the slot names the texture: {texts:?}"
    );
    assert_no_variant_label(&ui);
    assert!(
        written(&state, entity, "UiImage").is_empty(),
        "showing the slot writes nothing"
    );
}

/// An image showing nothing asks for a texture, as an empty script slot does.
#[test]
fn an_empty_rust_slot_asks_for_an_asset_of_its_kind() {
    let (world, entity) = world_with(UiImage { texture: None });
    let (ui, _) = frame(&world, entity, Input::default());
    let texts = texts_of(&ui);
    assert!(
        texts.iter().any(|text| text == "none — drop a texture"),
        "{texts:?}"
    );
    assert_no_variant_label(&ui);
}

/// A source's sound and a text's font are slots too, each naming its asset.
#[test]
fn a_sound_and_a_font_field_show_their_slots() {
    let mut world = GameWorld::new();
    let entity = world.spawn((
        AudioSource {
            sound: Some(AssetRef::Asset(uuid(ALARM))),
            ..AudioSource::default()
        },
        UiText {
            font: Some(AssetRef::Asset(uuid(SERIF))),
            ..UiText::default()
        },
        Name::new("Speaker"),
    ));
    let (ui, _) = frame(&world, entity, Input::default());
    let texts = texts_of(&ui);
    for name in ["alarm", "serif"] {
        assert!(
            texts.iter().any(|text| text.contains(name)),
            "the slot names {name}: {texts:?}"
        );
    }
    assert_no_variant_label(&ui);
}

/// A component that is a reference — an entity's mesh — is one slot on its
/// card: it reveals its asset, and offers no "Set to none", the mesh being
/// required.
#[test]
fn a_whole_component_reference_shows_the_slot_without_set_to_none() {
    let (world, entity) = world_with(AssetRef::<Mesh>::Asset(uuid(CRATE)));
    let (ui, _) = frame(
        &world,
        entity,
        Input {
            context_menu_open: true,
            ..Input::default()
        },
    );
    let texts = texts_of(&ui);
    assert!(
        texts.iter().any(|text| text.contains("crate")),
        "the slot names the mesh: {texts:?}"
    );
    assert_no_variant_label(&ui);
    let buttons = ui.buttons();
    assert!(
        buttons.iter().any(|text| text == "Reveal in Assets"),
        "{buttons:?}"
    );
    assert!(
        !buttons.iter().any(|text| text.contains("Set to none")),
        "a required reference cannot be set to none: {buttons:?}"
    );
}

// ─── What a pick, a drop and the menu write ─────────────────────────────────

/// **A pick writes the reference at the field's path**: one
/// `SetComponentJson` whose `texture` is `{"Asset": "<picked>"}`, and the
/// component then names the asset picked.
#[test]
fn picking_an_asset_for_a_rust_field_writes_it() {
    let (mut world, entity) = world_with(image_of(BRICK));
    let (_, mut state) = frame(
        &world,
        entity,
        Input {
            click_menu_open: true,
            clicks: clicking(&["moss"]),
            ..Input::default()
        },
    );
    let values = written(&state, entity, "UiImage");
    assert_eq!(values.len(), 1, "one write: {values:?}");
    assert_eq!(values[0]["texture"], asset_json(uuid(MOSS)), "{values:?}");

    apply_edits(&mut world, &mut state);
    let image = world
        .get_component::<UiImage>(entity)
        .expect("the image is still there");
    assert!(
        matches!(&image.texture, Some(AssetRef::Asset(picked)) if *picked == uuid(MOSS)),
        "the image shows the texture picked: {:?}",
        image.texture
    );
}

/// A pick on a component that is a reference writes the whole component.
#[test]
fn picking_an_asset_for_a_whole_component_reference_writes_it() {
    let (mut world, entity) = world_with(AssetRef::<Mesh>::Asset(uuid(CRATE)));
    let (_, mut state) = frame(
        &world,
        entity,
        Input {
            click_menu_open: true,
            clicks: clicking(&["barrel"]),
            ..Input::default()
        },
    );
    assert_eq!(
        written(&state, entity, "AssetRef<Mesh>"),
        [asset_json(uuid(BARREL))]
    );

    apply_edits(&mut world, &mut state);
    let mesh = world
        .get_component::<AssetRef<Mesh>>(entity)
        .expect("the mesh is still there");
    assert!(
        matches!(mesh, AssetRef::Asset(picked) if *picked == uuid(BARREL)),
        "{mesh:?}"
    );
}

/// A texture dropped on the image's slot is written there.
#[test]
fn dropping_an_asset_of_the_fields_kind_on_a_rust_slot_writes_it() {
    let (world, entity) = world_with(UiImage { texture: None });
    let (_, state) = frame(&world, entity, dropping(dragged(MOSS)));
    let values = written(&state, entity, "UiImage");
    assert_eq!(values.len(), 1, "one write: {values:?}");
    assert_eq!(values[0]["texture"], asset_json(uuid(MOSS)), "{values:?}");
}

/// **A drag of another kind leaves the slot as it was**: a mesh held over a
/// UI image's texture lights nothing, and released there writes nothing,
/// while a texture held over it lights it.
#[test]
fn dropping_a_wrong_kind_on_a_rust_slot_is_ignored() {
    let (world, entity) = world_with(UiImage { texture: None });
    let (idle, _) = frame(&world, entity, pointing());
    let (lit, _) = frame(&world, entity, hovering(dragged(MOSS)));
    assert_ne!(
        lit.drawn(),
        idle.drawn(),
        "a texture held over the texture slot lights it — the contrast this test needs"
    );

    let (held, _) = frame(&world, entity, hovering(dragged(CRATE)));
    assert_eq!(
        held.drawn(),
        idle.drawn(),
        "a mesh held over the texture slot"
    );
    let (_, state) = frame(&world, entity, dropping(dragged(CRATE)));
    assert!(
        written(&state, entity, "UiImage").is_empty(),
        "a mesh dropped on the texture slot writes nothing: {:?}",
        state.pending_edits
    );
}

/// **Set to none clears an optional reference**: the field is written
/// `null`, and the image then shows nothing.
#[test]
fn clearing_an_optional_rust_slot_writes_null() {
    let (mut world, entity) = world_with(image_of(BRICK));
    let (_, mut state) = frame(
        &world,
        entity,
        Input {
            context_menu_open: true,
            clicks: clicking(&["Set to none"]),
            ..Input::default()
        },
    );
    let values = written(&state, entity, "UiImage");
    assert_eq!(values.len(), 1, "one write: {values:?}");
    assert_eq!(values[0]["texture"], Value::Null, "{values:?}");

    apply_edits(&mut world, &mut state);
    let image = world
        .get_component::<UiImage>(entity)
        .expect("the image is still there");
    assert_eq!(image.texture, None);
}

// ─── A local and a made reference ───────────────────────────────────────────

/// **A local reference shows its variant as a chip**, "Procedural", and its
/// payload's fields stay editable below it.
#[test]
fn a_local_reference_shows_its_variant_and_fields() {
    let sphere = ProceduralMesh::new(ProceduralMeshKind::Sphere, [0.5, 16.0, 8.0, 0.0]);
    let (world, entity) = world_with(AssetRef::<Mesh>::Local(sphere));
    let (ui, _) = frame(&world, entity, Input::default());
    let texts = texts_of(&ui);
    assert!(
        texts.iter().any(|text| text.trim() == "Procedural"),
        "a chip names the variant: {texts:?}"
    );
    assert_no_variant_label(&ui);
    assert!(
        texts.iter().any(|text| text == "Kind"),
        "the payload's fields are walked below the chip: {texts:?}"
    );
    assert!(
        ui.has_text_field(),
        "the primitive's kind is still editable: {:?}",
        ui.drawn()
    );
}

/// **A made reference is read-only**: a chip "made in code", no picker, no
/// raw uuid to edit, and neither a pick nor a drop writes it.
#[test]
fn a_made_reference_is_read_only() {
    let made = AssetUUID::new_v5("made in a test");
    let (world, entity) = world_with(AssetRef::<Mesh>::Made(made));
    let (shown, _) = frame(&world, entity, Input::default());
    let texts = texts_of(&shown);
    assert!(
        texts.iter().any(|text| text.contains("made in code")),
        "a chip says the mesh is made in code: {texts:?}"
    );
    assert_no_variant_label(&shown);
    assert!(
        !shown.has_text_field(),
        "the made value's uuid is not editable: {:?}",
        shown.drawn()
    );

    let (tried, state) = frame(
        &world,
        entity,
        Input {
            click_menu_open: true,
            context_menu_open: true,
            clicks: clicking(&["crate", "Choose"]),
            ..dropping(dragged(CRATE))
        },
    );
    assert!(
        !tried.buttons().iter().any(|text| text.contains("crate")),
        "no picker offers a mesh: {:?}",
        tried.buttons()
    );
    assert!(
        written(&state, entity, "AssetRef<Mesh>").is_empty(),
        "a made reference is never written: {:?}",
        state.pending_edits
    );
}
