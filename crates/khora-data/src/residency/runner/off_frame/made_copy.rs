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

use crate::assets::AssetStore;
use crate::residency::runner::registration::{self, ResidencyRegistration};
use crate::residency::runner::{
    LandedTickets, MadeWith, PendingCopies, RequestHold, ResidencyLedger, Ticket, Wanted,
};

/// How one residency lands, or retires, a copy it made off the frame.
pub(crate) trait Landing: Send {
    /// Lands the copy into `store`, or retires it when another is the one wanted.
    fn land(self: Box<Self>, store: &AssetStore);
    /// Retires the copy, never stored: released at the next maintenance.
    fn retire(self: Box<Self>);
    /// Retires the copy, which neither landed nor was abandoned, and asks it
    /// again on its residency's next run when it was the copy in flight.
    fn retire_unlanded(self: Box<Self>);
}

/// A device copy made off the frame, or the refusal of its make, staged under the lease of its source.
///
/// Abandoned, or dropped without landing (no asset store to land in, no
/// reserve to stage it), it is retired and released at the next maintenance:
/// it never reaches the store, and its filing leaves the copies in flight. A
/// copy dropped so is asked again, as a copy that landed stale is.
pub struct MadeCopy {
    /// How it lands or retires; taken by the one that does.
    landing: Option<Box<dyn Landing>>,
}

impl MadeCopy {
    /// Returns what the make of the copy of `uuid` gave, for the residency `R`.
    pub(crate) fn of<R: Residency>(
        ledger: Arc<ResidencyLedger<R>>,
        uuid: AssetUUID,
        generation: u64,
        with: MadeWith,
        outcome: Outcome<R>,
        hold: Option<RequestHold>,
        parked: Option<Parked<R>>,
    ) -> Self {
        Self {
            landing: Some(Box::new(Made {
                ledger,
                uuid,
                generation,
                with,
                outcome,
                _hold: hold,
                parked,
            })),
        }
    }

    /// Lands the copy into `store`, or retires it when another is the one wanted.
    pub(crate) fn land(mut self, store: &AssetStore) {
        if let Some(landing) = self.landing.take() {
            landing.land(store);
        }
    }
}

impl Drop for MadeCopy {
    /// Retires a copy that neither landed nor was abandoned, and asks it again.
    fn drop(&mut self) {
        if let Some(landing) = self.landing.take() {
            landing.retire_unlanded();
        }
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
    fn abandon(mut self) {
        if let Some(landing) = self.landing.take() {
            landing.retire();
        }
    }
}

/// The copies parked in a pass, and the ticket one of them is parked under.
pub(crate) type Parked<R> = (Arc<PendingCopies<<R as Residency>::Resident>>, Ticket);

/// What the make of one copy gave.
pub(crate) enum Outcome<R: Residency> {
    /// The copy, made.
    Made(AssetHandle<R::Resident>),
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
    /// Keeps what the copy is made with until it has landed or is abandoned.
    _hold: Option<RequestHold>,
    /// Where the copy is parked in its pass, and under which ticket, if it was made.
    parked: Option<Parked<R>>,
}

impl<R: Residency> Made<R> {
    /// Takes the in-flight entry of the copy when it is still this one; returns whether it was.
    fn take_in_flight(&self) -> bool {
        self.ledger
            .take_in_flight_if(&self.uuid, self.generation, &self.with)
    }

    /// Queues the copy, if one was made, to be released at the next maintenance.
    fn retire_copy(outcome: Outcome<R>, ledger: &ResidencyLedger<R>) {
        if let Outcome::Made(copy) = outcome {
            ledger.releases.retired.lock_recovered().push(copy);
        }
    }

    /// Returns `with`, each dependency made in the copy's pass given the generation it landed with.
    ///
    /// `None` when one of them did not land: the copy was made on what is not there.
    fn landed_with(&self, store: &AssetStore) -> Option<MadeWith> {
        let landed = store.ledger::<LandedTickets>();
        self.with
            .iter()
            .map(
                |(dependency, generation)| match Ticket::in_place_of(*generation) {
                    Some(ticket) => landed
                        .generation(ticket)
                        .map(|landed| (*dependency, landed)),
                    None => Some((*dependency, *generation)),
                },
            )
            .collect()
    }

    /// Forgets the copy's ticket: it landed or was retired.
    fn unpark(&self) {
        if let Some((pending, ticket)) = &self.parked {
            pending.unpark(*ticket);
        }
    }

    /// Returns whether the source and each dependency's copy are still those the copy was made from.
    fn still_current(&self, store: &AssetStore, with: &MadeWith) -> bool {
        let (source, _) = store
            .ledger::<ResidencyLedger<R>>()
            .lineage
            .forms
            .lock_recovered()
            .resolve(self.uuid);
        let source = store
            .store::<R::Source>()
            .read_recovered()
            .generation(&source);
        source == Some(self.generation)
            && with.iter().all(|(dependency, generation)| {
                inventory::iter::<ResidencyRegistration>
                    .into_iter()
                    .filter(|maker| maker.wanted == Wanted::Dependency || maker.name == R::NAME)
                    .any(|maker| {
                        maker.copies.copy_generation(store, *dependency) == Some(*generation)
                    })
            })
    }
}

impl<R: Residency> Landing for Made<R> {
    fn land(self: Box<Self>, store: &AssetStore) {
        self.unpark();
        if !self.take_in_flight() {
            // Another copy was filed since, or the source went: this one is not wanted.
            Self::retire_copy(self.outcome, &self.ledger);
            return;
        }
        let Some(with) = self.landed_with(store) else {
            // Made on a copy of its pass that did not land: made again on what is there.
            Self::retire_copy(self.outcome, &self.ledger);
            self.ledger
                .next_run
                .asked
                .lock_recovered()
                .insert(self.uuid);
            return;
        };
        if !self.still_current(store, &with) {
            // Made from what changed since: made again from what is there now.
            Self::retire_copy(self.outcome, &self.ledger);
            self.ledger
                .next_run
                .asked
                .lock_recovered()
                .insert(self.uuid);
            return;
        }
        let Made {
            ledger,
            uuid,
            generation,
            outcome,
            parked,
            ..
        } = *self;
        match outcome {
            Outcome::Made(copy) => {
                drop(ledger);
                let landed = registration::replace_copy::<R>(store, uuid, copy, generation, with);
                if let Some((_, ticket)) = parked {
                    store.ledger::<LandedTickets>().record(ticket, landed);
                }
            }
            Outcome::Refused(refusal) => {
                log::error!("{refusal}");
                ledger.refused(uuid);
                drop(ledger);
                registration::wake_dependents::<R>(store, uuid);
            }
            Outcome::NotMade => {
                ledger.next_run.asked.lock_recovered().insert(uuid);
            }
        }
    }

    fn retire(self: Box<Self>) {
        self.unpark();
        self.take_in_flight();
        Self::retire_copy(self.outcome, &self.ledger);
    }

    fn retire_unlanded(self: Box<Self>) {
        self.unpark();
        if self.take_in_flight() {
            self.ledger
                .next_run
                .asked
                .lock_recovered()
                .insert(self.uuid);
        }
        Self::retire_copy(self.outcome, &self.ledger);
    }
}
