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

//! Where the levels a game opens as zones are read from.

use khora_core::asset::AssetUUID;
use khora_core::scene::SceneFile;

use crate::scene::{read_scene_file, Directives, LoadFailure, SceneRecord};

/// Reads a level's scene file by its asset, on any thread.
pub trait LevelSource: Send + Sync {
    /// Returns the bytes of the scene file of the level `id`.
    ///
    /// # Errors
    ///
    /// Why it cannot be read.
    fn level(&self, id: AssetUUID) -> Result<Vec<u8>, String>;

    /// Returns the level a directive calls `name`: its uuid, or its path where there are paths.
    fn level_named(&self, name: &str) -> Option<AssetUUID> {
        name.parse().ok()
    }

    /// Returns what the studio says of the games saved before a patch; nothing by default.
    ///
    /// # Errors
    ///
    /// Why its file cannot be read, or is refused.
    fn directives(&self) -> Result<Directives, String> {
        Ok(Directives::default())
    }
}

/// The levels of a game that has none to read.
pub struct NoLevels;

impl LevelSource for NoLevels {
    fn level(&self, id: AssetUUID) -> Result<Vec<u8>, String> {
        Err(format!("no levels to read {id} from"))
    }
}

/// Returns the file of the level `id` and what it holds, read from `levels`.
///
/// # Errors
///
/// The level is missing: it cannot be read. The message does not name it.
pub(in crate::scene) fn read_level(
    levels: &dyn LevelSource,
    id: AssetUUID,
) -> Result<(SceneFile, SceneRecord), LoadFailure> {
    let missing = |error: String| LoadFailure::of_missing(id, error);
    let file = levels.level(id).map_err(missing)?;
    let file = SceneFile::from_bytes(&file).map_err(|error| missing(error.to_string()))?;
    let record = read_scene_file(&file).map_err(|error| missing(error.to_string()))?;
    Ok((file, record))
}
