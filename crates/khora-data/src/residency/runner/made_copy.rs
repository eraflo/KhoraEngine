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

//! [`MadeCopy`]: a device copy made off the frame, staged for the boundary that lands it.

use std::sync::Arc;

use khora_core::asset::{AssetHandle, AssetUUID};
use khora_core::event::Supersedes;
use khora_core::lane::Staged;
use khora_core::residency::{Residency, ResidencyError};
use khora_core::sync::{LockExt, RwLockExt};

use super::registration::{self, ResidencyRegistration};
use super::{MadeWith, ResidencyLedger, Wanted};
use crate::assets::AssetStore;

/// How one residency lands, or retires, a copy it made off the frame.
pub(crate) trait Landing: Send {
    /// Lands the copy into `store`, or retires it when another is the one wanted.
    fn land(self: Box<Self>, store: &AssetStore);
    /// Retires the copy, never stored: released at the next maintenance.
    fn retire(self: Box<Self>);
}

/// A device copy made off the frame, or the refusal of its make, staged under the lease of its source.
///
/// Abandoned, it is retired and released at the next maintenance: it never reaches the store.
pub struct MadeCopy {
    landing: Box<dyn Landing>,
}

impl MadeCopy {
    /// Returns what the make of the copy of `uuid` gave, for the residency `R`.
    pub(crate) fn of<R: Residency>(
        ledger: Arc<ResidencyLedger<R>>,
        uuid: AssetUUID,
        generation: u64,
        with: MadeWith,
        outcome: Outcome<R>,
    ) -> Self {
        Self {
            landing: Box::new(Made {
                ledger,
                uuid,
                generation,
                with,
                outcome,
            }),
        }
    }

    /// Lands the copy into `store`, or retires it when another is the one wanted.
    pub(crate) fn land(self, store: &AssetStore) {
        self.landing.land(store);
    }
}

impl std::fmt::Debug for MadeCopy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MadeCopy").finish_non_exhaustive()
    }
}

impl Supersedes for MadeCopy {}

impl Staged for MadeCopy {
    /// Retires the copy: its source changed while it was made.
    ///
    /// Runs under the reserve's lock; it reaches only its ledger's leaf locks.
    fn abandon(self) {
        self.landing.retire();
    }
}

/// What the make of one copy gave.
pub(crate) enum Outcome<R: Residency> {
    /// The copy, made.
    Made(R::Resident),
    /// The device refused it.
    Refused(ResidencyError),
    /// Nothing was made: the source was gone, or at another generation.
    NotMade,
}

/// A copy of the residency `R` made off the frame.
struct Made<R: Residency> {
    ledger: Arc<ResidencyLedger<R>>,
    uuid: AssetUUID,
    generation: u64,
    with: MadeWith,
    outcome: Outcome<R>,
}

impl<R: Residency> Made<R> {
    /// Takes the in-flight entry of the copy when it is still this one; returns whether it was.
    fn take_in_flight(&self) -> bool {
        let mut in_flight = self.ledger.in_flight.lock_recovered();
        let current = in_flight
            .get(&self.uuid)
            .is_some_and(|(generation, with)| *generation == self.generation && *with == self.with);
        if current {
            in_flight.remove(&self.uuid);
        }
        current
    }

    /// Queues the copy, if one was made, to be released at the next maintenance.
    fn retire_copy(outcome: Outcome<R>, ledger: &ResidencyLedger<R>) {
        if let Outcome::Made(copy) = outcome {
            ledger.retired.lock_recovered().push(AssetHandle::new(copy));
        }
    }

    /// Returns whether the source and each dependency's copy are still those the copy was made from.
    fn still_current(&self, store: &AssetStore) -> bool {
        let (source, _) = store
            .ledger::<ResidencyLedger<R>>()
            .forms
            .lock_recovered()
            .resolve(self.uuid);
        let source = store
            .store::<R::Source>()
            .read_recovered()
            .generation(&source);
        source == Some(self.generation)
            && self.with.iter().all(|(dependency, generation)| {
                inventory::iter::<ResidencyRegistration>
                    .into_iter()
                    .filter(|maker| maker.wanted == Wanted::Dependency || maker.name == R::NAME)
                    .any(|maker| (maker.copy_generation)(store, *dependency) == Some(*generation))
            })
    }
}

impl<R: Residency> Landing for Made<R> {
    fn land(self: Box<Self>, store: &AssetStore) {
        if !self.take_in_flight() {
            // Another copy was filed since, or the source went: this one is not wanted.
            Self::retire_copy(self.outcome, &self.ledger);
            return;
        }
        if !self.still_current(store) {
            // Made from what changed since: made again from what is there now.
            Self::retire_copy(self.outcome, &self.ledger);
            self.ledger.asked.lock_recovered().insert(self.uuid);
            return;
        }
        let Made {
            ledger,
            uuid,
            generation,
            with,
            outcome,
        } = *self;
        match outcome {
            Outcome::Made(copy) => {
                let stale = {
                    let copies = store.store::<R::Resident>();
                    let mut copies = copies.write_recovered();
                    let stale = copies.remove(&uuid);
                    copies.insert(uuid, AssetHandle::new(copy));
                    stale
                };
                if let Some(stale) = stale {
                    registration::retire_taken::<R>(store, uuid, stale);
                }
                ledger.made.lock_recovered().made(uuid, generation, with);
            }
            Outcome::Refused(refusal) => {
                log::error!("{refusal}");
                ledger.made.lock_recovered().refuse(uuid);
            }
            Outcome::NotMade => {
                ledger.asked.lock_recovered().insert(uuid);
            }
        }
    }

    fn retire(self: Box<Self>) {
        {
            let mut in_flight = self.ledger.in_flight.lock_recovered();
            if in_flight.get(&self.uuid).is_some_and(|(generation, with)| {
                *generation == self.generation && *with == self.with
            }) {
                in_flight.remove(&self.uuid);
            }
        }
        Self::retire_copy(self.outcome, &self.ledger);
    }
}
