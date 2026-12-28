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
//! A stamp source giving each stamp as the world's imprints were laid from it.

use std::sync::Arc;

use khora_core::asset::AssetUUID;

use super::super::super::scene_record::SceneRecord;
use super::super::{StampRevisions, StampSource};

/// The stamps `source` reads, each as the world's imprints were laid from it.
///
/// What every load, spawn, copy, save and inspection of a running world reads through.
pub struct LaidStamps {
    /// Where a stamp is read from.
    pub source: Arc<dyn StampSource + Send + Sync>,
    /// The revisions the world's imprints were laid from.
    pub revisions: Arc<StampRevisions>,
}

impl StampSource for LaidStamps {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        self.revisions.as_laid(id, || self.source.stamp_now(id))
    }

    fn stamp_now(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        self.source.stamp_now(id)
    }

    fn restore(&self, stamps: Vec<(AssetUUID, SceneRecord)>) {
        self.revisions.restore(stamps);
    }
}
