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

use crate::asset::AssetService;

/// Reads a level's scene file by its asset, on any thread.
pub trait LevelSource: Send + Sync {
    /// Returns the bytes of the scene file of the level `id`.
    ///
    /// # Errors
    ///
    /// Why it cannot be read.
    fn level(&self, id: AssetUUID) -> Result<Vec<u8>, String>;
}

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
}
