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

//! Project scene paths.

mod load_report;
mod on_disk;
mod saves_whole;

use super::*;

/// The scene the editor saves by default is the one the runtime loads when
/// `runtime.json` names none. The SDK's test pins its fallback against the
/// same file.
#[test]
fn default_scene_path_is_the_one_the_runtime_falls_back_to() {
    let runtime_json: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../khora-sdk/tests/fixtures/runtime.json"
    ))
    .expect("the fixture is valid JSON");
    assert_eq!(
        Some(DEFAULT_SCENE_REL),
        runtime_json["default_scene"].as_str()
    );
}
