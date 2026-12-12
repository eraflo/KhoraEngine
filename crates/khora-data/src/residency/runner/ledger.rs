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

//! [`ResidencyLedger`]: what the runner keeps about one residency's copies.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use khora_core::asset::{AssetHandle, AssetUUID};
use khora_core::residency::Residency;
use khora_core::sync::LockExt;

use super::{FormIndex, MadeFrom, MadeWith, RequestsOut, Superseded};

/// What the runner keeps about the copies of the residency `R`, beside them in the asset store.
///
/// Its locks are taken in this order: `made`, then `asked`, `retired` or `in_flight`, each a leaf.
/// No lock of one ledger is held while another residency's is taken.
pub struct ResidencyLedger<R: Residency> {
    /// What each copy was made from, and which wait.
    pub(crate) made: Mutex<MadeFrom<R>>,
    /// The copies taken out of the store, released at the next maintenance.
    pub(crate) retired: Mutex<Vec<AssetHandle<R::Resident>>>,
    /// The requests out of the runner, each until it lands or is abandoned.
    pub(crate) out: Arc<RequestsOut>,
    /// The copies replaced by a newer one, kept while a copy made with them is.
    pub(crate) superseded: Mutex<Vec<Superseded<R>>>,
    /// The copies a dependent residency waits for, made on the next run.
    pub(crate) asked: Mutex<HashSet<AssetUUID>>,
    /// The source and form of each copy made in a form other than its base.
    pub(crate) forms: Mutex<FormIndex<R>>,
    /// The copies filed to be made off the frame, each with the source
    /// generation and the dependencies' copies it is made from.
    pub(crate) in_flight: Mutex<HashMap<AssetUUID, (u64, MadeWith)>>,
}

impl<R: Residency> Default for ResidencyLedger<R> {
    fn default() -> Self {
        Self {
            made: Mutex::new(MadeFrom::default()),
            retired: Mutex::new(Vec::new()),
            superseded: Mutex::new(Vec::new()),
            out: Arc::new(RequestsOut::default()),
            asked: Mutex::new(HashSet::new()),
            forms: Mutex::new(FormIndex::default()),
            in_flight: Mutex::new(HashMap::new()),
        }
    }
}

impl<R: Residency> ResidencyLedger<R> {
    /// Returns how many copies wait for the next maintenance to be released.
    pub fn retired_count(&self) -> usize {
        self.retired.lock_recovered().len()
    }

    /// Returns how many copies replaced by a newer one are kept while a copy made with them is.
    pub fn superseded_count(&self) -> usize {
        self.superseded.lock_recovered().len()
    }

    /// Returns whether a copy of `R` held, out of the runner or superseded was made with
    /// the copy of `dependency` at `generation`.
    pub fn made_with(&self, dependency: AssetUUID, generation: u64) -> bool {
        self.made
            .lock_recovered()
            .made_with(&dependency, generation)
            || self.out.made_with(dependency, generation)
            || self
                .superseded
                .lock_recovered()
                .iter()
                .any(|kept| kept.made_with(dependency, generation))
    }

    /// Returns whether the copy of `uuid` waits for a dependency's device copy.
    pub fn is_waiting(&self, uuid: &AssetUUID) -> bool {
        self.made.lock_recovered().is_waiting(uuid)
    }

    /// Returns whether a copy, made, waiting or in flight, depends on `uuid`.
    ///
    /// A copy in flight holds the dependencies it is made on until it lands:
    /// none is evicted from under it.
    pub fn depends_on(&self, uuid: &AssetUUID) -> bool {
        if self.made.lock_recovered().depends_on(uuid) {
            return true;
        }
        self.in_flight
            .lock_recovered()
            .values()
            .any(|(_, with)| with.iter().any(|(dependency, _)| dependency == uuid))
    }
}
