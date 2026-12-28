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

//! The changed assets, announced to the engine that holds copies of them.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use khora_core::asset::AssetUUID;
use khora_core::event::{Channel, WhenFull};
use khora_core::sync::LockExt;

use crate::asset::change::{AssetChanged, CHANGE_BACKLOG};

/// The assets whose bytes changed, each announced once until read.
///
/// After an overflow every asset served, here or by a replaced service, is named.
pub(in crate::asset) struct ChangeFeed {
    /// The changes not read yet.
    changes: Channel<AssetChanged>,
    /// Set when `changes` dropped an announcement it had no room for.
    lost: AtomicBool,
    /// Set with `lost`, until the stamps held are told: they are read, never served.
    all_unsure: AtomicBool,
    /// Set when the index was replaced, until the stamps held are told.
    reindexed: AtomicBool,
    /// What the replaced services served and this one has not decoded.
    ///
    /// The engine may still hold those copies, none a last good copy of this
    /// service's assets. Whole after every write: read through the poison.
    inherited: Mutex<HashSet<AssetUUID>>,
    /// The changed assets whose new value is being decoded.
    reloading: HashSet<AssetUUID>,
}

impl Default for ChangeFeed {
    fn default() -> Self {
        Self {
            changes: Channel::bounded(CHANGE_BACKLOG, WhenFull::DropOldest),
            lost: AtomicBool::new(false),
            all_unsure: AtomicBool::new(false),
            reindexed: AtomicBool::new(false),
            inherited: Mutex::default(),
            reloading: HashSet::new(),
        }
    }
}

impl ChangeFeed {
    /// Returns the channel the changes are announced on.
    pub(in crate::asset) fn channel(&self) -> &Channel<AssetChanged> {
        &self.changes
    }

    /// Announces that the bytes of `uuid` changed.
    pub(in crate::asset) fn announce(&self, uuid: AssetUUID) {
        let dropped = self.changes.dropped();
        self.changes.send(AssetChanged(uuid));
        if self.changes.dropped() != dropped {
            self.lost.store(true, Ordering::Relaxed);
            self.all_unsure.store(true, Ordering::Relaxed);
        }
    }

    /// Returns, once, whether announcements were lost: any asset may have changed.
    pub(in crate::asset) fn take_all_unsure(&self) -> bool {
        self.all_unsure.swap(false, Ordering::Relaxed)
    }

    /// Notes that the index was replaced.
    pub(in crate::asset) fn note_reindexed(&self) {
        self.reindexed.store(true, Ordering::Relaxed);
    }

    /// Returns, once, whether the index was replaced.
    pub(in crate::asset) fn take_reindexed(&self) -> bool {
        self.reindexed.swap(false, Ordering::Relaxed)
    }

    /// Takes every asset announced since the last take.
    ///
    /// After an overflow, the assets of `served` and the inherited ones too, once.
    pub(in crate::asset) fn take(&self, served: &HashSet<AssetUUID>) -> HashSet<AssetUUID> {
        let mut changed: HashSet<AssetUUID> = (self.changes.drain().into_iter())
            .map(|AssetChanged(uuid)| uuid)
            .collect();
        if self.lost.swap(false, Ordering::Relaxed) {
            log::warn!(
                "AssetService: more than {CHANGE_BACKLOG} assets changed at once; every asset \
                 served is reloaded"
            );
            changed.extend(served.iter().copied());
            changed.extend(self.inherited.lock_recovered().iter().copied());
        }
        changed
    }

    /// Inherits and announces what the service of `outgoing` had served or inherited.
    ///
    /// `served` holds the assets that service served.
    pub(in crate::asset) fn inherit(&self, outgoing: &ChangeFeed, served: &HashSet<AssetUUID>) {
        let mut replaced = outgoing.inherited.lock_recovered().clone();
        replaced.extend(served.iter().copied());
        for uuid in &replaced {
            self.announce(*uuid);
        }
        self.inherited.lock_recovered().extend(replaced);
    }

    /// Returns whether the engine's copy of `uuid` may be a replaced service's.
    pub(in crate::asset) fn is_inherited(&self, uuid: &AssetUUID) -> bool {
        self.inherited.lock_recovered().contains(uuid)
    }

    /// Records that this service decoded `uuid`: it is inherited no more.
    pub(in crate::asset) fn disinherit(&self, uuid: &AssetUUID) {
        self.inherited.lock_recovered().remove(uuid);
    }

    /// Takes the changed assets whose new value is being decoded.
    pub(in crate::asset) fn take_reloading(&mut self) -> HashSet<AssetUUID> {
        std::mem::take(&mut self.reloading)
    }

    /// Adds `uuids` to the changed assets whose new value is being decoded.
    pub(in crate::asset) fn keep_reloading(&mut self, uuids: HashSet<AssetUUID>) {
        self.reloading.extend(uuids);
    }
}
