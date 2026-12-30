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

/// Reads a level's scene file by its asset, on any thread.
pub trait LevelSource: Send + Sync {
    /// Returns the bytes of the scene file of the level `id`.
    ///
    /// # Errors
    ///
    /// Why it cannot be read.
    fn level(&self, id: AssetUUID) -> Result<Vec<u8>, String>;
}

/// The levels of a game that has none to read.
pub struct NoLevels;

impl LevelSource for NoLevels {
    fn level(&self, id: AssetUUID) -> Result<Vec<u8>, String> {
        Err(format!("no levels to read {id} from"))
    }
}
