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

//! A stamp source that refuses the stamp being written.

use khora_core::asset::AssetUUID;

use super::super::super::scene_record::SceneRecord;
use super::super::StampSource;

/// A source that refuses one stamp — the one being written: a stamp never
/// links to itself, so an imprint of it inside it is written whole.
pub(in crate::scene::stamp) struct Except<'a> {
    pub(in crate::scene::stamp) source: &'a dyn StampSource,
    pub(in crate::scene::stamp) written: AssetUUID,
}

impl StampSource for Except<'_> {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        if id == self.written {
            return Err(format!("{id} is the stamp being written"));
        }
        self.source.stamp(id)
    }

    fn stamp_now(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        if id == self.written {
            return self.stamp(id);
        }
        self.source.stamp_now(id)
    }
}
