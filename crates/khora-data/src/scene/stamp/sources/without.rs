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

//! A stamp source some stamps are left out of.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

use khora_core::asset::AssetUUID;

use super::super::super::scene_record::SceneRecord;
use super::super::StampSource;

/// The stamps of another source, those of a game that goes without some.
pub(in crate::scene) struct Without<'a> {
    source: &'a dyn StampSource,
    missing: BTreeSet<AssetUUID>,
    /// Whether each stamp asked for is left out, itself or for one it holds.
    known: RefCell<HashMap<AssetUUID, bool>>,
}

impl<'a> Without<'a> {
    /// Creates the stamps of `source` without `missing`, nor any that holds one of them.
    pub(in crate::scene) fn new(
        source: &'a dyn StampSource,
        missing: impl IntoIterator<Item = AssetUUID>,
    ) -> Self {
        Self {
            source,
            missing: missing.into_iter().collect(),
            known: RefCell::default(),
        }
    }
}

impl StampSource for Without<'_> {
    fn stamp(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        self.source.stamp(id)
    }

    fn stamp_now(&self, id: AssetUUID) -> Result<SceneRecord, String> {
        self.source.stamp_now(id)
    }

    fn is_left_out(&self, id: AssetUUID) -> bool {
        if self.missing.is_empty() {
            return false;
        }
        if self.missing.contains(&id) {
            return true;
        }
        if let Some(known) = self.known.borrow().get(&id) {
            return *known;
        }
        // Until it is known: one that holds itself comes back here, and stops.
        self.known.borrow_mut().insert(id, false);
        let read = self.source.stamp(id).unwrap_or_default();
        let mut nested = read.imprints.iter();
        let is_left_out = nested.any(|imprint| self.is_left_out(imprint.stamp));
        self.known.borrow_mut().insert(id, is_left_out);
        is_left_out
    }
}
