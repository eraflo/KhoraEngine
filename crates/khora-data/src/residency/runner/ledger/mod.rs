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

mod form_index;
mod lineage;
mod made_from;
mod next_run;
mod off_frame;
mod refusals;
mod releases;
mod superseded;

use khora_core::asset::AssetUUID;
use khora_core::residency::Residency;
use khora_core::sync::LockExt;

pub use form_index::FormIndex;
pub(crate) use lineage::Lineage;
pub use made_from::{MadeFrom, MadeWith};
pub(crate) use next_run::NextRun;
pub(crate) use off_frame::OffFrame;
pub(crate) use refusals::Refusals;
pub(crate) use releases::Releases;
pub(in crate::residency::runner) use superseded::Superseded;

/// What the runner keeps about the copies of the residency `R`, beside them in the asset store.
///
/// Its locks are taken in this order: `lineage.made`, then `next_run.asked`,
/// `releases.retired`, `off_frame.in_flight`, `lineage.bases` or
/// `refusals.failing`, each a leaf. No lock of one ledger is held while
/// another residency's is taken.
pub struct ResidencyLedger<R: Residency> {
    /// What each copy is made from.
    pub(crate) lineage: Lineage<R>,
    /// The copies out of the store, released by the maintenance.
    pub(crate) releases: Releases<R>,
    /// The copies filed to be made off the frame.
    pub(crate) off_frame: OffFrame,
    /// The copies the device refused.
    pub(crate) refusals: Refusals,
    /// What the next run takes up beside the arrivals.
    pub(crate) next_run: NextRun,
}

impl<R: Residency> Default for ResidencyLedger<R> {
    fn default() -> Self {
        Self {
            lineage: Lineage::default(),
            releases: Releases::default(),
            off_frame: OffFrame::default(),
            refusals: Refusals::default(),
            next_run: NextRun::default(),
        }
    }
}

impl<R: Residency> ResidencyLedger<R> {
    /// Returns how many copies wait for the next maintenance to be released.
    pub fn retired_count(&self) -> usize {
        self.releases.retired_count()
    }

    /// Returns how many copies replaced by a newer one are kept while a copy made with them is.
    pub fn superseded_count(&self) -> usize {
        self.releases.superseded_count()
    }

    /// Returns whether a copy of `R` held, out of the runner or superseded was made with
    /// the copy of `dependency` at `generation`.
    pub fn made_with(&self, dependency: AssetUUID, generation: u64) -> bool {
        self.lineage
            .made
            .lock_recovered()
            .made_with(&dependency, generation)
            || self.off_frame.out.made_with(dependency, generation)
            || self
                .releases
                .superseded
                .lock_recovered()
                .iter()
                .any(|kept| kept.made_with(dependency, generation))
    }

    /// Records that the device refused the copy of `uuid`: tried again on the next run.
    pub(crate) fn refused(&self, uuid: AssetUUID) {
        self.lineage.made.lock_recovered().refuse(uuid);
        self.refusals.failing.lock_recovered().insert(uuid);
    }

    /// Returns whether the copy of `uuid` is being made again: in flight, its last make not refused.
    ///
    /// A copy made on it waits for it; one whose make keeps being refused is
    /// not waited for, the copy held being what is drawn.
    pub(crate) fn remaking(&self, uuid: &AssetUUID) -> bool {
        self.off_frame.in_flight.lock_recovered().contains_key(uuid)
            && !self.refusals.failing.lock_recovered().contains(uuid)
    }

    /// Returns whether the copy of `uuid` waits for a dependency's device copy.
    pub fn is_waiting(&self, uuid: &AssetUUID) -> bool {
        self.lineage.made.lock_recovered().is_waiting(uuid)
    }

    /// Returns whether a copy, made, waiting or in flight, depends on `uuid`.
    ///
    /// A copy in flight holds the dependencies it is made on until it lands:
    /// none is evicted from under it.
    pub fn depends_on(&self, uuid: &AssetUUID) -> bool {
        if self.lineage.made.lock_recovered().depends_on(uuid) {
            return true;
        }
        self.off_frame
            .in_flight
            .lock_recovered()
            .values()
            .any(|(_, with)| with.iter().any(|(dependency, _)| dependency == uuid))
    }
}
