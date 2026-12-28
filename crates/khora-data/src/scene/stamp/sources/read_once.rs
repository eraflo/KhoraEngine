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

//! A stamp source that reads each stamp of another once.

use std::cell::RefCell;
use std::collections::HashMap;

use khora_core::asset::AssetUUID;

use super::super::super::scene_record::SceneRecord;
use super::super::StampSource;

/// A source that reads each stamp once: an expansion asks for the same
/// stamp under every imprint of it, and at every level it nests.
pub(in crate::scene::stamp) struct ReadOnce<'a> {
    source: &'a dyn StampSource,
    read: RefCell<HashMap<AssetUUID, Result<SceneRecord, String>>>,
    read_now: RefCell<HashMap<AssetUUID, Result<SceneRecord, String>>>,
}

impl<'a> ReadOnce<'a> {
    pub(in crate::scene::stamp) fn new(source: &'a dyn StampSource) -> Self {
        Self {
            source,
            read: RefCell::new(HashMap::new()),
            read_now: RefCell::new(HashMap::new()),
        }
    }
}

impl StampSource for ReadOnce<'_> {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        if let Some(read) = self.read.borrow().get(&id) {
            return read.clone();
        }
        let read = self.source.stamp(id);
        self.read.borrow_mut().insert(id, read.clone());
        read
    }

    fn stamp_now(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        if let Some(read) = self.read_now.borrow().get(&id) {
            return read.clone();
        }
        let read = self.source.stamp_now(id);
        self.read_now.borrow_mut().insert(id, read.clone());
        read
    }
}
