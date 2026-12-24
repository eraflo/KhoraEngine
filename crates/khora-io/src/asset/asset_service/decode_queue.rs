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

//! The decodes filed for the `loading` family, and which of them are out.

use std::collections::HashMap;
use std::sync::Arc;

use khora_core::asset::{AssetUUID, DecodeRequest};
use khora_core::event::{Channel, WhenFull};

use super::Key;
use crate::asset::generations::Generations;

/// How many decode requests wait for the `loading` family; past it, a request
/// is refused and asked for again on a later frame.
pub(in crate::asset) const REQUEST_BACKLOG: usize = 4096;

/// The decodes asked of the `loading` family: one of an asset as a type is out at a time.
///
/// A decode filed before a change of a file it reads is never installed, and
/// whatever makes one not come asks for the references to be read whole again.
pub(in crate::asset) struct DecodeQueue {
    /// Where the requests are filed.
    requests: Channel<DecodeRequest>,
    /// The decodes filed and not come back, each with its stamp.
    ///
    /// The stamp tells the one out from one filed before it and turned down since.
    pending: HashMap<Key, u64>,
    /// Each asset's generation, which a decode in flight holds to.
    generations: Arc<Generations>,
    /// Whether what the references name must be read whole again.
    reconcile: bool,
}

impl Default for DecodeQueue {
    fn default() -> Self {
        Self {
            requests: Channel::bounded(REQUEST_BACKLOG, WhenFull::Reject),
            pending: HashMap::new(),
            generations: Arc::default(),
            reconcile: false,
        }
    }
}

impl DecodeQueue {
    /// Returns the channel the requests are filed on.
    pub(in crate::asset) fn requests(&self) -> Channel<DecodeRequest> {
        self.requests.clone()
    }

    /// Returns the counter the requests are stamped with.
    pub(in crate::asset) fn generations(&self) -> Arc<Generations> {
        Arc::clone(&self.generations)
    }

    /// Files the decode of `key`, unless one is out that no lease turned down.
    ///
    /// A full backlog refuses it: it is not out, and a reconcile is wanted.
    pub(in crate::asset) fn file(&mut self, key: Key) {
        let (uuid, type_id) = key;
        // Asked even of a decode that is not out: a note left behind would
        // file a second one later.
        let turned_down = self.generations.take_abandoned(uuid, type_id);
        let out = self.pending.get(&key).copied();
        if out.is_some() && out != turned_down {
            return;
        }
        let generation = self.generations.now();
        self.pending.insert(key, generation);
        let dropped = self.requests.dropped();
        self.requests.send(DecodeRequest {
            uuid,
            type_id,
            generation,
        });
        if self.requests.dropped() != dropped {
            self.pending.remove(&key);
            self.reconcile = true;
            log::warn!("asset {uuid}: the decode backlog is full, asked for again later");
        }
    }

    /// Returns whether a decode of `key` is filed and has not come back.
    pub(in crate::asset) fn is_out(&self, key: &Key) -> bool {
        self.pending.contains_key(key)
    }

    /// Returns the decodes filed that have not come back.
    #[cfg(test)]
    pub(in crate::asset) fn out(&self) -> std::collections::HashSet<Key> {
        self.pending.keys().copied().collect()
    }

    /// Records that the decode of `key` came back, whatever it gave.
    pub(in crate::asset) fn came_back(&mut self, key: &Key) {
        self.pending.remove(key);
    }

    /// Records that the bytes of `file` changed: no decode that read it is installed.
    pub(in crate::asset) fn outdate(&self, file: &AssetUUID) {
        self.generations.bump(file);
    }

    /// Outdates every decode filed, none of which is out any more, and wants a reconcile.
    pub(in crate::asset) fn outdate_all(&mut self) {
        self.generations.bump_all();
        self.pending.clear();
        self.reconcile = true;
    }

    /// Outdates every decode, those stamped by the counter `former` included.
    ///
    /// Such a decode may hold to either: leased before the counters changed, or
    /// after. Both are moved above every stamp either gave.
    fn outdate_all_on(&mut self, former: &Generations) {
        let reached = former.now().max(self.generations.now());
        former.bump_all_past(reached);
        self.generations.bump_all_past(reached);
        self.pending.clear();
        self.reconcile = true;
    }

    /// Asks for what the references name to be read whole again.
    pub(in crate::asset) fn want_reconcile(&mut self) {
        self.reconcile = true;
    }

    /// Returns whether a reconcile is wanted, and clears it.
    ///
    /// A decode a lease turned down wants one, and is out no more.
    pub(in crate::asset) fn take_reconcile(&mut self) -> bool {
        for (key, filed) in self.generations.take_all_abandoned() {
            // One filed since is out, and still to come.
            if self.pending.get(&key) == Some(&filed) {
                self.pending.remove(&key);
                self.reconcile = true;
            }
        }
        std::mem::take(&mut self.reconcile)
    }

    /// Files on `requests` from here on, stamped with `generations`, and outdates every decode.
    pub(in crate::asset) fn join(
        &mut self,
        requests: Channel<DecodeRequest>,
        generations: Arc<Generations>,
    ) {
        self.requests = requests;
        // The stamps on a channel come of the counter its family serves.
        let former = std::mem::replace(&mut self.generations, generations);
        self.outdate_all_on(&former);
    }

    /// Swaps channel and counter with `outgoing`, and outdates every decode; neither has one out.
    ///
    /// Whether `outgoing` wants a reconcile stays as it was.
    pub(in crate::asset) fn adopt(&mut self, outgoing: &mut DecodeQueue) {
        std::mem::swap(&mut self.requests, &mut outgoing.requests);
        std::mem::swap(&mut self.generations, &mut outgoing.generations);
        outgoing.pending.clear();
        self.outdate_all_on(&outgoing.generations);
    }
}
