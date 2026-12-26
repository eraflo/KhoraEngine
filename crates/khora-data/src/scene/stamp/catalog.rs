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

//! The set of stamps a project holds, for a script to check its spawns
//! against in its turn.

use std::collections::BTreeSet;
use std::sync::{Arc, RwLock};

use khora_core::asset::AssetUUID;
use khora_core::sync::RwLockExt;

/// The stamp identities a project holds, a `Runtime` resource replaced whole on reindex.
///
/// A frame reads one shared snapshot, so a reindex mid-frame never changes what
/// one turn sees. A clone shares the same catalog.
#[derive(Debug, Default, Clone)]
pub struct StampCatalog {
    stamps: Arc<RwLock<Arc<BTreeSet<AssetUUID>>>>,
}

impl StampCatalog {
    /// Returns a catalog holding no stamp.
    pub fn new() -> Self {
        Self::default()
    }

    /// Makes `stamps` the catalog's whole content.
    pub fn replace(&self, stamps: impl IntoIterator<Item = AssetUUID>) {
        let stamps = Arc::new(stamps.into_iter().collect());
        // A panic while replacing leaves a whole set, the old or the new.
        *self.stamps.write_recovered() = stamps;
    }

    /// Returns whether the catalog holds the stamp `uuid`.
    pub fn holds(&self, uuid: AssetUUID) -> bool {
        self.snapshot().contains(&uuid)
    }

    /// Returns the catalog as it is now, shared.
    pub fn snapshot(&self) -> Arc<BTreeSet<AssetUUID>> {
        Arc::clone(&self.stamps.read_recovered())
    }
}
