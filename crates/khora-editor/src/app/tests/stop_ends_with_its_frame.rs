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
//! **A Stop ends within its own frame**: what is asked once the panels show the scene given
//! back is made of it, and what was asked before is gone with the play.

use std::sync::Arc;

use khora_sdk::editor_ui::{EditorRequest, MenuAction, PropertyEdit, Transport};
use khora_sdk::khora_core::asset::AssetUUID;
use khora_sdk::khora_data::ecs::Imprint;
use khora_sdk::prelude::ecs::*;
use khora_sdk::{InputEvent, KeyCode, PlayMode};

use super::app_frames::{Editor, ProjectOnDisk};
use crate::commands::spawn_stamp;
use crate::tests::editor_frames::{is_restoring, names, play_mode};

/// **An edit asked of the scene given back is made**, on the first frame whose panels show
/// it, and the undo history of the play is empty.
#[test]
fn an_edit_asked_after_the_boundary_of_a_stop_is_made() {
    let mut editor = Editor::new();
    editor.press(Transport::Play);
    assert_eq!(play_mode(&editor.app.editor_state), PlayMode::Playing);
    (editor.world).spawn((Transform::identity(), Name::new("Spawned in play")));
    editor.record_an_edit();

    editor.press(Transport::Stop);
    assert!(!is_restoring(&editor.app.editor_state));
    assert_eq!(names(&editor.world), ["Root"]);
    assert!(!editor.can_undo(), "an edit of the play can be undone");

    editor.type_name("Edited");
    editor.frame();
    assert_eq!(names(&editor.world), ["Edited"]);
    editor.frame();
    assert_eq!(names(&editor.world), ["Edited"]);
}

/// **An edit asked before the scene is back is gone**, a load of the game still in flight:
/// from the frame of the Stop to the one that ends the wait, the panels show the play.
#[test]
fn an_edit_asked_before_a_stop_is_done_is_refused() {
    let mut editor = Editor::new();
    editor.press(Transport::Play);
    editor.file_an_empty_scene();

    editor.type_name("Too early");
    editor.press(Transport::Stop);
    assert!(is_restoring(&editor.app.editor_state), "premise");
    editor.type_name("Still too early");
    editor.frame();
    assert!(!is_restoring(&editor.app.editor_state), "premise");
    assert_eq!(names(&editor.world), ["Root"]);

    editor.type_name("Edited");
    editor.frame();
    assert_eq!(
        names(&editor.world),
        ["Edited"],
        "nothing asked before is left"
    );
}

/// **An edit made of the play is never one of the scene**: asked on the frame Stop is
/// pressed on, before the scene is back, it holds the play's values.
#[test]
fn an_edit_made_of_the_play_on_the_frame_of_a_stop_never_reaches_the_scene() {
    let mut editor = Editor::new();
    let root = editor.root;
    editor.state().select(root);
    editor.press(Transport::Play);
    {
        let mut placed = (editor.world.get_component_mut::<Transform>(root)).expect("placed");
        placed.translation.y = -100.0;
    }
    editor.frame();

    // The inspector sends back the whole component it shows, one field typed.
    let edit = {
        let state = editor.state();
        let cards = state
            .inspected
            .as_ref()
            .map(|inspected| &inspected.components_json);
        cards.and_then(|cards| {
            let card = cards.iter().find(|card| card.type_name == "Transform")?;
            Some(PropertyEdit::SetComponentJson {
                entity: root,
                type_name: card.type_name.clone(),
                value: card.value.clone(),
            })
        })
    };
    (editor.state()).push_edit(edit.expect("the inspector shows it"));
    editor.press(Transport::Stop);
    editor.frame();

    assert!(!is_restoring(&editor.app.editor_state), "premise");
    let placed = editor.world.get_component::<Transform>(root).copied();
    assert_eq!(
        placed,
        Some(Transform::identity()),
        "the play's value is in the scene"
    );
}

/// **What was asked of the play is never done to the scene**: a request naming an entity,
/// asked before the scene is back, on the frame of the Stop or while it waits for a load.
#[test]
fn a_request_asked_before_a_stop_is_done_never_reaches_the_scene() {
    type Ask = fn(EntityId) -> EditorRequest;
    let asks: [(&str, Ask); 3] = [
        ("delete", |entity| EditorRequest::DeleteEntity { entity }),
        ("delete the selection", |_| {
            EditorRequest::Menu(MenuAction::Delete)
        }),
        ("duplicate", |entity| EditorRequest::DuplicateEntity {
            entity,
        }),
    ];
    let mut reached = Vec::new();
    for waits in [false, true] {
        for (what, asked) in asks {
            let mut editor = Editor::new();
            let root = editor.root;
            editor.state().select(root);
            editor.press(Transport::Play);
            if waits {
                editor.file_an_empty_scene();
            }
            editor.ask(asked(root));
            editor.press(Transport::Stop);
            assert_eq!(is_restoring(&editor.app.editor_state), waits, "premise");
            for _ in 0..3 {
                // The panels still show the play until the boundary that ends the wait.
                if is_restoring(&editor.app.editor_state) {
                    editor.ask(asked(root));
                }
                editor.frame();
            }
            assert!(!is_restoring(&editor.app.editor_state), "premise");
            if names(&editor.world) != ["Root"] {
                reached.push((what, waits, names(&editor.world)));
            }
        }
    }
    assert!(
        reached.is_empty(),
        "(asked, Stop waits, the scene): {reached:?}"
    );
}

/// **A value typed as Play is pressed is of the scene**: it is there after Stop.
#[test]
fn an_edit_pending_as_play_is_pressed_is_of_the_scene() {
    let mut editor = Editor::new();

    editor.type_name("Typed");
    editor.press(Transport::Play);
    assert_eq!(play_mode(&editor.app.editor_state), PlayMode::Playing);
    assert_eq!(names(&editor.world), ["Typed"], "the play has it too");
    editor.press(Transport::Stop);

    assert_eq!(names(&editor.world), ["Typed"]);
}

/// **A key pressed over the play never acts on the scene**: received before the scene is
/// back, Delete is of the play, on the frame of the Stop or on the one that ends its wait.
#[test]
fn a_key_pressed_before_a_stop_is_done_never_reaches_the_scene() {
    let mut reached = Vec::new();
    for waits in [false, true] {
        let mut editor = Editor::new();
        let root = editor.root;
        editor.state().select(root);
        editor.press(Transport::Play);
        if waits {
            editor.file_an_empty_scene();
            editor.press(Transport::Stop);
            assert!(is_restoring(&editor.app.editor_state), "premise");
        } else {
            editor.ask(EditorRequest::Transport(Transport::Stop));
        }
        editor.inputs = vec![InputEvent::KeyPressed {
            key_code: KeyCode::Delete,
        }];
        editor.frame();

        assert!(!is_restoring(&editor.app.editor_state), "premise");
        if names(&editor.world) != ["Root"] {
            reached.push(waits);
        }
    }
    assert!(reached.is_empty(), "deleted, the Stop waits: {reached:?}");
}

/// **A revert asked of the play is never one of the scene**: the edits it makes wait for the
/// next frame, the one Stop is pressed on.
#[test]
fn a_revert_asked_the_frame_before_a_stop_never_reaches_the_scene() {
    let project = ProjectOnDisk::new("revert-before-stop");
    project.write_stamp();
    let mut editor = Editor::new();
    let vfs = project.open();
    editor.app.project_vfs = Some(Arc::clone(&vfs));
    let stamp = AssetUUID::new_v5(ProjectOnDisk::STAMP);
    spawn_stamp(Some(&vfs), &mut editor.world, stamp, None);
    let is_imprint = |entity: &EntityId| editor.world.get_component::<Imprint>(*entity).is_some();
    let crate_ = editor
        .world
        .iter_entities()
        .find(is_imprint)
        .expect("it is laid");
    let name = |editor: &Editor| {
        let name = editor.world.get_component::<Name>(crate_);
        name.map(|name| name.as_str().to_owned())
    };
    let rename = |editor: &mut Editor, to: &str| {
        *editor
            .world
            .get_component_mut::<Name>(crate_)
            .expect("named") = Name::new(to);
    };
    rename(&mut editor, "Authored");
    editor.press(Transport::Play);
    rename(&mut editor, "Played");

    editor.ask(EditorRequest::RevertToStamp { entity: crate_ });
    editor.frame();
    assert!(!editor.state().pending_edits.is_empty(), "premise");
    editor.press(Transport::Stop);
    editor.frame();

    assert_eq!(name(&editor).as_deref(), Some("Authored"));
}
