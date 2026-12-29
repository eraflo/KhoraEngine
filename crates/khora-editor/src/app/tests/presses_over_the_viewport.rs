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

//! **A press on what is drawn over the viewport is never one on the scene**: a click on
//! Play keeps the selection, and the wheel over a card zooms nothing.

use khora_sdk::prelude::MouseButton;
use khora_sdk::InputEvent;

use super::app_frames::Editor;

/// A card in the middle of the viewport, and points on it and beside it.
const VIEWPORT: [f32; 4] = [0.0, 0.0, 640.0, 480.0];
const CARD: [f32; 4] = [300.0, 400.0, 100.0, 40.0];
const ON_THE_CARD: (f32, f32) = (320.0, 420.0);
const ON_THE_SCENE: (f32, f32) = (500.0, 420.0);

/// Returns an editor, its root selected, the cursor at `at` over a viewport the card covers.
fn pointing_at(at: (f32, f32)) -> Editor {
    let mut editor = Editor::new();
    let root = editor.root;
    {
        let mut state = editor.state();
        state.viewport_screen_rect = Some(VIEWPORT);
        state.viewport_covers = vec![CARD];
        state.select(root);
    }
    editor.app.input.last_cursor_pos = Some(at);
    editor
}

fn press(editor: &mut Editor, button: MouseButton) {
    editor
        .inputs
        .push(InputEvent::MouseButtonPressed { button });
    editor.frame();
}

/// Empty space lets go of the selection; a card over it does not.
#[test]
fn a_click_on_a_card_keeps_the_selection() {
    for (at, kept) in [(ON_THE_CARD, true), (ON_THE_SCENE, false)] {
        let mut editor = pointing_at(at);
        let root = editor.root;

        press(&mut editor, MouseButton::Left);

        assert_eq!(editor.state().is_selected(root), kept, "at {at:?}");
    }
}

/// The camera is grabbed on the scene alone, but a grab goes on over a card and ends there.
#[test]
fn a_camera_drag_starts_on_the_scene_and_ends_anywhere() {
    let button = MouseButton::Middle;
    let mut editor = pointing_at(ON_THE_CARD);
    press(&mut editor, button);
    assert!(!editor.app.input.middle_down, "started on the card");

    let mut editor = pointing_at(ON_THE_SCENE);
    press(&mut editor, button);
    assert!(editor.app.input.middle_down);
    editor.app.input.last_cursor_pos = Some(ON_THE_CARD);
    editor.frame();
    assert!(editor.app.input.middle_down, "the drag goes on over it");
    let released = InputEvent::MouseButtonReleased { button };
    editor.inputs.push(released);
    editor.frame();
    assert!(!editor.app.input.middle_down);
}

/// The wheel over a card is not a zoom.
#[test]
fn the_wheel_zooms_over_the_scene_alone() {
    for (at, zooms) in [(ON_THE_CARD, false), (ON_THE_SCENE, true)] {
        let mut editor = pointing_at(at);
        let eye = |editor: &Editor| {
            let camera = editor.app.camera.lock().expect("the camera");
            camera.view_info(VIEWPORT[2], VIEWPORT[3]).camera_position
        };
        let before = eye(&editor);

        editor.inputs.push(InputEvent::MouseWheelScrolled {
            delta_x: 0.0,
            delta_y: 1.0,
        });
        editor.frame();

        assert_eq!(eye(&editor) != before, zooms, "at {at:?}");
    }
}
