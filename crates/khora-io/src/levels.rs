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

use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_core::sync::LockExt;
use khora_data::scene::Directives;

pub use khora_data::scene::{LevelSource, NoLevels};

use crate::asset::AssetService;
use crate::trust::ProjectFile;

/// The levels of a project or a shipped game, read as its assets are.
pub struct AssetLevels {
    /// Reads the files behind the trust boundary.
    assets: Arc<Mutex<AssetService>>,
}

impl AssetLevels {
    /// Reads levels through `assets`, whatever project it has open by then.
    pub fn new(assets: Arc<Mutex<AssetService>>) -> Self {
        Self { assets }
    }
}

impl LevelSource for AssetLevels {
    fn level(&self, id: AssetUUID) -> Result<Vec<u8>, String> {
        // A reader keeps the index of when it was taken: one a read, and the lock let go.
        let reader = self.assets.lock_recovered().reader();
        let read = reader.read_raw(&id);
        read.map_err(|error| format!("the level {id} cannot be read: {error:#}"))
    }

    /// Finds it by its path under the assets, or by its uuid.
    fn level_named(&self, name: &str) -> Option<AssetUUID> {
        let reader = self.assets.lock_recovered().reader();
        let index = reader.index();
        index.uuid_at(name).or_else(|| {
            let id = name.parse().ok()?;
            index.get_metadata(&id).map(|_| id)
        })
    }

    /// Reads `saves.ron` at the project's root, or the one packed with the game, at each call.
    fn directives(&self) -> Result<Directives, String> {
        let reader = self.assets.lock_recovered().reader();
        let read = reader.project_file(ProjectFile::SaveDirectives);
        let read = read.map_err(|error| format!("saves.ron cannot be read: {error:#}"))?;
        let Some(bytes) = read else {
            return Ok(Directives::default());
        };
        parse_directives(&bytes)
    }
}

/// Returns the directives a `saves.ron` of `bytes` gives.
///
/// # Errors
///
/// What is wrong with it, the file named.
pub(crate) fn parse_directives(bytes: &[u8]) -> Result<Directives, String> {
    let text = std::str::from_utf8(bytes);
    let text = text.map_err(|error| format!("saves.ron is no text: {error}"))?;
    Directives::parse(text).map_err(|error| format!("saves.ron: {error}"))
}
