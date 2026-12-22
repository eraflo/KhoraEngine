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

//! The frame time the Control Plane shows as aimed for: the DCC's setpoint.

use super::*;
use khora_tool_ui::testing::RecordingUiBuilder;

/// **The panel names the frame time the DCC aims for, everywhere.** On a 144 Hz
/// display, 6.94 ms: no text of the panel still says 16.67.
#[test]
fn the_panel_names_the_frame_time_the_dcc_aims_for() {
    let context = DccContext {
        setpoint: std::time::Duration::from_secs_f64(1.0 / 144.0),
        ..DccContext::default()
    };
    let mut panel = ControlPlanePanel::new(
        Arc::new(Mutex::new(EditorState::default())),
        khora_tool_ui::khora_dark(),
        None,
        Some(Arc::new(std::sync::RwLock::new(context))),
        None,
    );
    let mut ui = RecordingUiBuilder::new(1400.0, 900.0);

    panel.ui(&mut ui);

    let texts = ui.texts();
    assert!(
        texts.iter().any(|text| text.contains("6.94ms")),
        "the setpoint is shown: {texts:?}"
    );
    let other: Vec<_> = (texts.iter())
        .filter(|text| text.contains("16.67ms"))
        .collect();
    assert!(other.is_empty(), "another target is shown: {other:?}");
}
