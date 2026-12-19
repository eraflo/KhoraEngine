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

use khora_core::asset::{AssetHandle, AssetUUID};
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
/// `releases.retired`, `releases.superseded`, `off_frame.in_flight`,
/// `lineage.bases` or `refusals.failing`, then the uses count, each a leaf. No
/// lock of one ledger is held while another residency's is taken.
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
        self.lineage.uses(dependency, generation) > 0
            || self.off_frame.out.made_with(dependency, generation)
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

    /// Returns whether a copy, made, waiting, in flight or asked in a derived
    /// form, depends on `uuid`.
    ///
    /// A copy in flight holds the dependencies it is made on until it lands:
    /// none is evicted from under it. A derived form holds its base from the
    /// moment it is asked, before its first run links it.
    pub fn depends_on(&self, uuid: &AssetUUID) -> bool {
        if self.lineage.made.lock_recovered().depends_on(uuid) {
            return true;
        }
        let in_flight = self
            .off_frame
            .in_flight
            .lock_recovered()
            .values()
            .any(|(_, with)| with.iter().any(|(dependency, _)| dependency == uuid));
        in_flight
            || self
                .lineage
                .bases
                .lock_recovered()
                .values()
                .any(|base| base == uuid)
    }

    /// Records that the copy of `uuid` was made from the source generation `source` and from `with`.
    ///
    /// Each copy in `with` gains a use; those of the record it replaces lose one.
    pub(crate) fn record_made(&self, uuid: AssetUUID, source: u64, with: MadeWith) {
        let mut made = self.lineage.made.lock_recovered();
        let before = made.with_of(&uuid).unwrap_or_default();
        self.lineage.gain(&with);
        made.made(uuid, source, with);
        self.lineage.lose(&before);
    }

    /// Records that `uuid` waits for a device copy of some of `dependencies`.
    ///
    /// The copies its last record was made with lose a use.
    pub(crate) fn record_waiting(&self, uuid: AssetUUID, dependencies: Vec<AssetUUID>) {
        let mut made = self.lineage.made.lock_recovered();
        let before = made.with_of(&uuid).unwrap_or_default();
        made.wait(uuid, dependencies);
        self.lineage.lose(&before);
    }

    /// Forgets every record of `uuid`: its copy, its wait, its links.
    ///
    /// The copies its record was made with lose a use.
    pub(crate) fn forget(&self, uuid: &AssetUUID) {
        let mut made = self.lineage.made.lock_recovered();
        let before = made.with_of(uuid).unwrap_or_default();
        made.forget(uuid);
        self.lineage.lose(&before);
    }

    /// Forgets what the copy of `uuid` was made from, keeping its links: it is made again.
    ///
    /// The copies its record was made with lose a use.
    pub(crate) fn forget_copy(&self, uuid: &AssetUUID) {
        let mut made = self.lineage.made.lock_recovered();
        let before = made.with_of(uuid).unwrap_or_default();
        made.forget_copy(uuid);
        self.lineage.lose(&before);
    }

    /// Files the copy of `uuid`, from the source generation `generation`, in flight on `with`.
    ///
    /// Each copy in `with` gains a use; those of the entry it replaces lose one.
    pub(crate) fn file_in_flight(&self, uuid: AssetUUID, generation: u64, with: MadeWith) {
        self.lineage.gain(&with);
        let before = self
            .off_frame
            .in_flight
            .lock_recovered()
            .insert(uuid, (generation, with));
        if let Some((_, before)) = before {
            self.lineage.lose(&before);
        }
    }

    /// Takes the in-flight entry of `uuid`, if any: its copies lose a use.
    pub(crate) fn take_in_flight(&self, uuid: &AssetUUID) -> Option<(u64, MadeWith)> {
        let taken = self.off_frame.in_flight.lock_recovered().remove(uuid);
        if let Some((_, with)) = &taken {
            self.lineage.lose(with);
        }
        taken
    }

    /// Takes the in-flight entry of `uuid` when it is the one filed from
    /// `generation` on `with`; returns whether it was.
    pub(crate) fn take_in_flight_if(
        &self,
        uuid: &AssetUUID,
        generation: u64,
        with: &MadeWith,
    ) -> bool {
        let taken = {
            let mut in_flight = self.off_frame.in_flight.lock_recovered();
            let current = in_flight
                .get(uuid)
                .is_some_and(|(filed, filed_with)| *filed == generation && filed_with == with);
            if current {
                in_flight.remove(uuid)
            } else {
                None
            }
        };
        match taken {
            Some((_, with)) => {
                self.lineage.lose(&with);
                true
            }
            None => false,
        }
    }

    /// Keeps `stale`, a copy replaced by a newer one: each copy it was made with gains a use.
    pub(crate) fn supersede(&self, stale: Superseded<R>) {
        self.lineage.gain(&stale.with);
        self.releases.superseded.lock_recovered().push(stale);
    }

    /// Takes out the superseded copy of `uuid` at `generation`, to be released; its copies lose a use.
    pub(crate) fn release_superseded(
        &self,
        uuid: AssetUUID,
        generation: u64,
    ) -> Option<AssetHandle<R::Resident>> {
        let taken = {
            let mut superseded = self.releases.superseded.lock_recovered();
            let found = superseded
                .iter()
                .position(|kept| kept.uuid == uuid && kept.generation == generation)?;
            superseded.swap_remove(found)
        };
        self.lineage.lose(&taken.with);
        Some(taken.copy)
    }

    /// Recounts the uses of each dependency's copy from the copies recorded
    /// made, filed in flight and kept superseded: what the uses count must equal.
    #[cfg(test)]
    pub(crate) fn recounted_uses(&self) -> std::collections::HashMap<(AssetUUID, u64), usize> {
        let mut uses = std::collections::HashMap::new();
        let mut count = |with: &MadeWith| {
            for used in with {
                *uses.entry(*used).or_insert(0) += 1;
            }
        };
        for with in self.lineage.made.lock_recovered().every_with() {
            count(with);
        }
        for (_, with) in self.off_frame.in_flight.lock_recovered().values() {
            count(with);
        }
        for kept in self.releases.superseded.lock_recovered().iter() {
            count(&kept.with);
        }
        uses
    }

    /// Returns the uuid, generation and dependencies of every superseded copy kept.
    pub(crate) fn superseded(&self) -> Vec<(AssetUUID, u64, MadeWith)> {
        self.releases
            .superseded
            .lock_recovered()
            .iter()
            .map(|kept| (kept.uuid, kept.generation, kept.with.clone()))
            .collect()
    }
}

#[cfg(test)]
mod tests;
