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

//! The stamps as a world's imprints were laid from them at one moment.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_core::sync::LockExt;

use super::super::super::scene_record::SceneRecord;
use super::super::{HeldStamps, StampRevisions, StampSource};

/// What was read of a stamp: its record, or why there is none.
type Read = Result<Arc<SceneRecord>, String>;

/// The revisions held at one moment, whatever follows since.
///
/// A stamp none was held of is read from its library, once: every reader gets the same.
pub struct FrozenStamps {
    held: HashMap<AssetUUID, Arc<SceneRecord>>,
    library: Arc<dyn StampSource + Send + Sync>,
    /// What the library gave. Never held while it is read.
    read: Mutex<HashMap<AssetUUID, Read>>,
}

impl FrozenStamps {
    /// Freezes what `revisions` holds, the others read from `library`.
    pub fn of(revisions: &StampRevisions, library: Arc<dyn StampSource + Send + Sync>) -> Self {
        Self::then(revisions.held_now(), library)
    }

    /// Returns the stamps as `held` has them, the others read from `library`.
    pub fn then(held: HeldStamps, library: Arc<dyn StampSource + Send + Sync>) -> Self {
        Self {
            held: held.0,
            library,
            read: Mutex::new(HashMap::new()),
        }
    }
}

impl StampSource for FrozenStamps {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        if let Some(held) = self.held.get(&id) {
            return Ok(SceneRecord::clone(held));
        }
        let known = self.read.lock_recovered().get(&id).cloned();
        let read = match known {
            Some(read) => read,
            None => {
                let read = self.library.stamp(id).map(Arc::new);
                let mut kept = self.read.lock_recovered();
                kept.entry(id).or_insert(read).clone()
            }
        };
        read.map(|record| SceneRecord::clone(&record))
    }
}
