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

//! What names the fields of a type whose struct is read under older names too.

use khora_core::asset::font::Font;
use khora_core::asset::kinds;

use super::*;
use crate::ecs::AssetRef;

/// A lettering whose reference is also read under an older name.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct Lettering {
    size: f32,
    #[serde(alias = "typeface")]
    font: Option<AssetRef<Font>>,
}

/// **The root's fields are named by the names given**: the trace lists the
/// older name beside the current ones, so it cannot tell which field is which;
/// given the current names, the reference is found by its own.
#[test]
fn traced_once_names_the_root_fields_by_the_names_given() {
    let named = std::sync::OnceLock::new();
    assert_eq!(
        traced_once::<Lettering>(&named, "Lettering", &["size", "font"]).asset_paths,
        [AssetPath {
            steps: vec![AssetStep::Field("font"), AssetStep::Some],
            kind: kinds::FONT,
        }]
    );
    let unnamed = std::sync::OnceLock::new();
    assert!(
        traced_once::<Lettering>(&unnamed, "Lettering", &[])
            .asset_paths
            .is_empty(),
        "a struct read under more names than it has fields is not walked without its names"
    );
}
