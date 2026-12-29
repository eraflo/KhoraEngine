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

//! **The viewport says what is drawn over it**, so that a press on a button or a card is
//! never taken for one on the scene behind.

use std::sync::{Arc, Mutex};

use khora_sdk::editor_ui::{EditorPanel, EditorState, UiTheme};
use khora_sdk::ViewportTextureHandle;
use khora_tool_ui::testing::RecordingUiBuilder;

use super::super::ViewportPanel;
use crate::camera::EditorCamera;

/// The state after `frames` frames of the viewport over a 1200 x 700 image.
fn shown(frames: usize) -> EditorState {
    let state = Arc::new(Mutex::new(EditorState::default()));
    let mut panel = ViewportPanel::new(
        ViewportTextureHandle(1),
        Arc::clone(&state),
        Arc::new(Mutex::new(EditorCamera::default())),
        UiTheme::default(),
    );
    for _ in 0..frames {
        panel.ui(&mut RecordingUiBuilder::new(1200.0, 700.0).with_viewport_image());
    }
    let after = state.lock().expect("the editor state").clone();
    after
}

/// The tools at the top left, the axes at the top right, the stats at the bottom left and
/// the transport at the bottom centre are covered; the rest is the scene's.
#[test]
fn the_buttons_and_cards_cover_the_viewport() {
    let state = shown(1);
    let [x, y, w, h] = state.viewport_screen_rect.expect("shown");

    for (what, at) in [
        ("tools", [30.0, 30.0]),
        ("axes", [w - 46.0, 46.0]),
        ("stats", [30.0, h - 30.0]),
        ("transport", [w * 0.5, h - 30.0]),
    ] {
        let takes = state.viewport_takes(x + at[0], y + at[1]);
        assert!(!takes, "a press on the {what} is the scene's");
    }
    assert!(state.viewport_takes(x + w * 0.5, y + h * 0.5));
    assert!(state.viewport_takes(x + w - 30.0, y + h - 30.0));
}

/// A frame says what it drew, not what the former ones did.
#[test]
fn the_covers_are_those_of_the_last_frame() {
    assert_eq!(shown(3).viewport_covers, shown(1).viewport_covers);
}
