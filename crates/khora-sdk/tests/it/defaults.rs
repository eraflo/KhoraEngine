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

//! The values games, the editor and the runtime rely on: the first viewport,
//! the runtime's file and its defaults, a window's defaults.

#[test]
fn primary_viewport_names_the_first_viewport() {
    assert_eq!(
        khora_sdk::PRIMARY_VIEWPORT,
        khora_sdk::ViewportTextureHandle(0)
    );
    assert_eq!(
        khora_sdk::prelude::PRIMARY_VIEWPORT,
        khora_sdk::PRIMARY_VIEWPORT
    );
}

#[test]
fn runtime_config_file_and_defaults_are_the_documented_ones() {
    assert_eq!(khora_sdk::RUNTIME_CONFIG_FILE, "runtime.json");
    assert_eq!(khora_sdk::DEFAULT_SCENE_REL_PATH, "scenes/default.kscene");
    let defaults = khora_sdk::RuntimeConfig::defaults();
    assert_eq!(defaults.project_name, "Khora Runtime");
    assert_eq!(defaults.default_scene, khora_sdk::DEFAULT_SCENE_REL_PATH);
    assert_eq!(defaults.window_title, None);
    assert_eq!(defaults.window_title(), "Khora Runtime");
    assert_eq!(defaults.preset, None);
}

#[test]
fn window_config_defaults_are_the_documented_ones() {
    let config = khora_sdk::WindowConfig::default();
    assert_eq!(config.title, "Khora Engine");
    assert_eq!((config.width, config.height), (1024, 768));
    assert!(config.icon.is_none());
}
