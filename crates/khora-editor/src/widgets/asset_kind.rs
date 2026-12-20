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

//! The word a sentence names a kind of asset by. Its icon is the kind's own
//! ([`AssetKind::icon`]).

use khora_sdk::khora_core::asset::AssetKind;

/// Returns the word a sentence names an asset of `kind` by: its name, `"prefab"`, `"sound"`, …
pub fn asset_kind_noun(kind: AssetKind) -> &'static str {
    kind.name()
}

#[cfg(test)]
mod tests {
    use khora_sdk::khora_core::asset::kinds;

    use super::*;

    /// **Each kind is named by its own word**, the one the index writes — a
    /// sound is a `sound`.
    #[test]
    fn each_asset_kind_is_named_by_its_noun() {
        let named: Vec<&str> = [
            kinds::PREFAB,
            kinds::SOUND,
            kinds::MATERIAL,
            kinds::MESH,
            kinds::TEXTURE,
            kinds::SCENE,
            kinds::FONT,
        ]
        .into_iter()
        .map(asset_kind_noun)
        .collect();
        assert_eq!(
            named,
            ["prefab", "sound", "material", "mesh", "texture", "scene", "font"]
        );
    }
}
