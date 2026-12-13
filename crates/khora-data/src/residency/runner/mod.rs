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

//! The residency runner: one `DataSystem` body for every [`Residency`].
//!
//! It reads what changed since its last run — the sources that landed, the
//! dependencies' copies made again, the references written — and, for each
//! uuid, takes the copy off when its source went, waits while a dependency
//! has no device copy, leaves a current copy alone and otherwise makes it.
//! A copy replaced or taken off is retired, and released at the next
//! maintenance, after the frame's render.

mod carry;
mod chain;
mod chained_requests;
mod copies;
mod copy_device;
mod copy_pass;
mod copy_request;
mod form_index;
mod intake;
mod landed_tickets;
mod ledger;
mod made_copy;
mod made_from;
mod made_off_frame;
mod making;
mod pending_copies;
mod registration;
mod request_hold;
mod requests_out;
mod residency_copies;
mod superseded;
mod ticket;
mod wanted;

use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, RwLock};

use khora_core::asset::{Asset, AssetHandle, AssetUUID, NamedAsset};
use khora_core::event::Channel;
use khora_core::lane::OutputDeck;
use khora_core::residency::{Form, Needed, Residency, ResidencyError};
use khora_core::sync::{LockExt, RwLockExt};
use khora_core::Runtime;

pub use chained_requests::ChainedRequests;
pub use copies::Copies;
pub use copy_device::CopyDevice;
pub use copy_pass::CopyPass;
pub use copy_request::{CopyRequest, COPY_BACKLOG};
pub use form_index::FormIndex;
pub use intake::take_in_copies;
pub use landed_tickets::LandedTickets;
pub use ledger::ResidencyLedger;
pub use made_copy::MadeCopy;
pub use made_from::{MadeFrom, MadeWith};
pub use made_off_frame::MadeOffFrame;
pub use pending_copies::PendingCopies;
pub use registration::ResidencyRegistration;
pub(crate) use request_hold::RequestHold;
pub(crate) use requests_out::RequestsOut;
pub use residency_copies::ResidencyCopies;
use superseded::Superseded;
pub use ticket::Ticket;
pub use wanted::Wanted;

use making::Making;

use crate::assets::{
    declared_references_changed, ArrivalsRead, AssetReferenceRegistration, AssetStore,
    AssetValueRegistration, Assets, Followed, NamedSet, ReferenceScan,
};
use crate::ecs::{SystemContext, Tick, World};

/// Runs the residency `R` for one frame, its copies made on the frame: the body of its `DataSystem`.
///
/// Does nothing while the runtime has no asset store, or `R` no target.
pub fn run_residency<R: Residency>(
    world: &mut World,
    runtime: &Runtime,
    _deck: &mut OutputDeck,
    ctx: SystemContext,
) {
    let Some(store) = runtime.resources.get::<AssetStore>() else {
        return;
    };
    let Some(registration) = ResidencyRegistration::named(R::NAME) else {
        return;
    };
    let Some(mut target) = R::target(runtime) else {
        return;
    };
    Runner::<R> {
        world,
        runtime,
        store,
        registration,
        since: ctx.since,
        ledger: store.ledger::<ResidencyLedger<R>>(),
        sources: store.store::<R::Source>(),
        copies: store.store::<R::Resident>(),
    }
    .run(Making::OnFrame(&mut target));
}

/// Runs the residency `R`, made off the frame, for one frame: the body of its `DataSystem`.
///
/// Its copies are filed on the runtime's `Channel<CopyRequest<R::Device>>`,
/// each carrying its make, for the kind of work its device's domain
/// registers; with no channel for its device, the frame makes them.
pub fn run_residency_off_frame<R: MadeOffFrame>(
    world: &mut World,
    runtime: &Runtime,
    deck: &mut OutputDeck,
    ctx: SystemContext,
) {
    let channel = runtime
        .look_up::<Channel<CopyRequest<R::Device>>>()
        .filter(|_| <R::Device as CopyDevice>::ready(runtime));
    let Some(channel) = channel else {
        run_residency::<R>(world, runtime, deck, ctx);
        return;
    };
    let Some(store) = runtime.resources.get::<AssetStore>() else {
        return;
    };
    let Some(registration) = ResidencyRegistration::named(R::NAME) else {
        return;
    };
    let filing = |uuid, generation, with, hold, base| {
        CopyRequest::of::<R>(uuid, generation, with)
            .held(hold)
            .on_base(base)
            .file_on(channel)
    };
    Runner::<R> {
        world,
        runtime,
        store,
        registration,
        since: ctx.since,
        ledger: store.ledger::<ResidencyLedger<R>>(),
        sources: store.store::<R::Source>(),
        copies: store.store::<R::Resident>(),
    }
    .run(Making::Filed(&filing));
}

/// One run of the residency `R`.
struct Runner<'a, R: Residency> {
    world: &'a World,
    runtime: &'a Runtime,
    store: &'a AssetStore,
    registration: &'static ResidencyRegistration,
    since: Tick,
    ledger: Arc<ResidencyLedger<R>>,
    sources: Arc<RwLock<Assets<R::Source>>>,
    copies: Arc<RwLock<Assets<R::Resident>>>,
}

impl<R: Residency> Runner<'_, R> {
    fn run(&self, mut making: Making<'_, '_, R>) {
        let mut queue = self.candidates();
        let mut reclaimed = false;
        // The copies a reclaim left on the room it gave back, carried first.
        if let Making::OnFrame(target) = &mut making {
            self.carry_stranded(&mut **target, &mut reclaimed, &mut queue);
        }
        // What the listed holders name, read once a run, when a candidate asks.
        let mut named_by: Option<NamedSet> = None;
        // The copies put back behind their base form this run, each once.
        let mut behind_base = HashSet::new();
        while let Some(uuid) = queue.pop_front() {
            let (source_uuid, form) = self.ledger.forms.lock_recovered().resolve(uuid);
            let source = {
                let sources = self.sources.read_recovered();
                sources
                    .get(&source_uuid)
                    .cloned()
                    .zip(sources.generation(&source_uuid))
            };
            let Some((source, generation)) = source else {
                self.take_off(uuid);
                continue;
            };
            let wanted_by_name = form == <R::Form as Form>::BASE
                && match self.registration.wanted {
                    Wanted::Named => true,
                    Wanted::NamedBy(holders) => named_by
                        .get_or_insert_with(|| {
                            NamedSet::scan_holders(self.world, self.runtime, holders)
                        })
                        .named_by(holders, source_uuid, <R::Source as Asset>::KIND),
                    Wanted::Dependency => false,
                };
            if !wanted_by_name && !self.registration.wanted_as_dependency(self.store, uuid) {
                // No copy depends on it: one held would go stale unseen.
                self.take_off(uuid);
                continue;
            }

            // A derived form is made on its base form's copy; a base form on
            // the copies of what its source needs, in the forms it names.
            let mut linked = Vec::new();
            let mut with = MadeWith::new();
            let mut missing = false;
            // Waits on a dependency being made again (see `stale` below).
            let mut stale = false;
            let mut base_copy_held = None;
            let mut derived_from = None;
            if let Some(base) = R::derives(form, self.runtime) {
                let base_copy = AssetUUID::form_of(source_uuid, base.label());
                derived_from = Some(base_copy);
                self.ledger.bases.lock_recovered().insert(uuid, base_copy);
                linked.push(base_copy);
                let held = {
                    let copies = self.copies.read_recovered();
                    copies
                        .generation(&base_copy)
                        .zip(copies.get(&base_copy).cloned())
                };
                match held {
                    Some((copy, handle)) => {
                        with.push((base_copy, copy));
                        base_copy_held = Some(handle);
                        stale |= self.ledger.remaking(&base_copy);
                    }
                    None => {
                        self.registration
                            .copies
                            .ask(self.store, source_uuid, base.label());
                        missing = true;
                        if behind_base.insert(uuid) {
                            queue.push_front(uuid);
                            queue.push_front(base_copy);
                        }
                    }
                }
            } else {
                self.ledger.bases.lock_recovered().remove(&uuid);
                let mut needed = Vec::new();
                R::needs(&source, &mut needed);
                for Needed {
                    kind,
                    uuid: dependency,
                    form: label,
                } in needed
                {
                    let Some(maker) = ResidencyRegistration::dependency_of_kind(kind) else {
                        continue;
                    };
                    let copy_uuid = AssetUUID::form_of(dependency, label);
                    if linked.contains(&copy_uuid) {
                        continue;
                    }
                    linked.push(copy_uuid);
                    match maker.copies.copy_generation(self.store, copy_uuid) {
                        Some(copy) => {
                            with.push((copy_uuid, copy));
                            stale |= maker.copies.remaking(self.store, copy_uuid);
                        }
                        None => {
                            maker.copies.ask(self.store, dependency, label);
                            missing = true;
                        }
                    }
                }
            }
            if missing {
                self.retire(&uuid);
                self.ledger.made.lock_recovered().wait(uuid, linked);
                // A copy chained on a dependency not landed yet stays in flight:
                // it lands with that dependency.
                let mut in_flight = self.ledger.in_flight.lock_recovered();
                let chained = in_flight.get(&uuid).is_some_and(|(_, with)| {
                    with.iter()
                        .any(|(_, generation)| Ticket::in_place_of(*generation).is_some())
                });
                if !chained {
                    in_flight.remove(&uuid);
                }
                continue;
            }
            if stale {
                // The copy held, if any, stays bound until the dependency's pass
                // or arrival remakes it. A dependency whose last make was refused
                // is not being made again: the copies held are what is drawn.
                if !self.copies.read_recovered().contains(&uuid) {
                    self.ledger.made.lock_recovered().wait(uuid, linked);
                }
                continue;
            }
            if self
                .ledger
                .made
                .lock_recovered()
                .is_current(&uuid, generation, &with)
                && self.copies.read_recovered().contains(&uuid)
            {
                continue;
            }

            let target = match &mut making {
                Making::Filed(filing) => {
                    self.file(*filing, uuid, generation, with, derived_from);
                    continue;
                }
                Making::OnFrame(target) => &mut **target,
            };
            let made = match &base_copy_held {
                Some(base) => R::derive(base, form, target),
                None => R::make(&source, form, target),
            };
            match made {
                Ok(copy) => {
                    registration::replace_copy::<R>(
                        self.store,
                        uuid,
                        AssetHandle::new(copy),
                        generation,
                        with,
                    );
                }
                Err(refusal) if refusal.no_room && !reclaimed => {
                    reclaimed = true;
                    if R::reclaim(target) {
                        self.carry_held(target, Some(uuid), &mut queue);
                    } else {
                        self.carry_left(target, uuid, &mut reclaimed, &mut queue);
                        self.refuse(uuid, generation, &refusal);
                    }
                }
                Err(refusal) => {
                    // Its old copy, left where it stood by a reclaim, is carried
                    // now, ahead of the copies not made yet.
                    self.carry_left(target, uuid, &mut reclaimed, &mut queue);
                    self.refuse(uuid, generation, &refusal);
                }
            }
        }
    }

    /// Records that the target refused the copy of `uuid` from the source
    /// generation `generation`: logged once for it, tried again on the next run.
    fn refuse(&self, uuid: AssetUUID, generation: u64, refusal: &ResidencyError) {
        self.ledger.log_refusal(uuid, generation, refusal);
        self.ledger.refused(uuid);
        registration::wake_dependents::<R>(self.store, uuid);
    }

    /// Files the copy of `uuid` at `generation` on `with`, unless that very copy is in flight.
    ///
    /// A refused filing is retried on the next run.
    fn file(
        &self,
        filing: &dyn Fn(AssetUUID, u64, MadeWith, RequestHold, Option<AssetUUID>) -> bool,
        uuid: AssetUUID,
        generation: u64,
        with: MadeWith,
        base: Option<AssetUUID>,
    ) {
        let filed = self
            .ledger
            .in_flight
            .lock_recovered()
            .get(&uuid)
            .is_some_and(|(filed, filed_with)| *filed == generation && *filed_with == with);
        if filed {
            return;
        }
        let hold = self.ledger.out.hold(with.clone());
        if !filing(uuid, generation, with.clone(), hold, base) {
            self.ledger.made.lock_recovered().refuse(uuid);
            return;
        }
        self.ledger
            .in_flight
            .lock_recovered()
            .insert(uuid, (generation, with));
    }

    /// Returns every uuid whose copy may differ from its source, once each.
    fn candidates(&self) -> VecDeque<AssetUUID> {
        let mut seen = HashSet::new();
        let mut queue = VecDeque::new();
        let mut push = |uuid: AssetUUID| {
            if seen.insert(uuid) {
                queue.push_back(uuid);
            }
        };

        {
            let mut made = self.ledger.made.lock_recovered();
            made.take_refused().into_iter().for_each(&mut push);
        }
        let asked = std::mem::take(&mut *self.ledger.asked.lock_recovered());
        asked.into_iter().for_each(&mut push);

        // The sources that landed, were replaced or went.
        let read = self.sources.read_recovered().arrivals(R::NAME);
        match read {
            ArrivalsRead::Since(arrivals) => {
                let forms = self.ledger.forms.lock_recovered();
                let woken: Vec<AssetUUID> = arrivals
                    .iter()
                    .flat_map(|arrival| {
                        std::iter::once(arrival.uuid).chain(forms.copies_of(arrival.uuid))
                    })
                    .collect();
                drop(forms);
                woken.into_iter().for_each(&mut push);
            }
            ArrivalsRead::Resync => {
                self.wanted_sources().into_iter().for_each(&mut push);
                let forms: Vec<AssetUUID> = self.ledger.forms.lock_recovered().every_copy();
                forms.into_iter().for_each(&mut push);
                let held: Vec<AssetUUID> = self.copies.read_recovered().keys().collect();
                held.into_iter().for_each(&mut push);
                let known: Vec<AssetUUID> = self.ledger.made.lock_recovered().known().collect();
                known.into_iter().for_each(&mut push);
            }
        }

        // The dependencies whose device copy was made, made again or taken off,
        // this residency's own among them: a derived form waits on its base.
        for maker in inventory::iter::<ResidencyRegistration> {
            if maker.wanted != Wanted::Dependency && maker.name != R::NAME {
                continue;
            }
            match maker.copies.copy_arrivals(self.store, R::NAME) {
                ArrivalsRead::Since(arrivals) => {
                    let made = self.ledger.made.lock_recovered();
                    let woken: Vec<AssetUUID> = arrivals
                        .iter()
                        .flat_map(|arrival| made.dependents_of(&arrival.uuid))
                        .collect();
                    drop(made);
                    woken.into_iter().for_each(&mut push);
                }
                ArrivalsRead::Resync => {
                    let linked: Vec<AssetUUID> =
                        self.ledger.made.lock_recovered().linked().collect();
                    linked.into_iter().for_each(&mut push);
                }
            }
        }

        // A source named again after its copy was evicted.
        match self.registration.wanted {
            Wanted::Named => self.named_again().into_iter().for_each(&mut push),
            Wanted::NamedBy(holders) => {
                self.named_by_since(holders).into_iter().for_each(&mut push)
            }
            Wanted::Dependency => {}
        }
        queue
    }

    /// Returns the stored sources without a copy that something names again.
    ///
    /// Read from the references written since the last run, what the values
    /// that landed since name, and, while a stored source has no copy, the
    /// resources, which have no change ticks; each closed over what the stored
    /// values name.
    fn named_again(&self) -> Vec<AssetUUID> {
        let mut named = Vec::new();
        named_since(self.world, self.since, &mut named);
        let mut resynced = false;
        for binding in inventory::iter::<AssetValueRegistration> {
            if binding.kind == <R::Source as Asset>::KIND {
                continue;
            }
            let mut followed = Followed::default();
            (binding.follow)(self.store, R::NAME, &mut followed);
            named.append(&mut followed.dependencies);
            resynced |= followed.resynced;
        }
        if resynced {
            return self.wanted_sources();
        }
        // Every copy's source is stored once the run's arrivals are read, so a
        // store holding fewer copies than sources is one with a source to make.
        // A source missed for a frame by that count is found on the next: the
        // resources are read again while it lacks its copy.
        let sources = self.sources.read_recovered();
        let copies = self.copies.read_recovered();
        if copies.len() < sources.len() {
            for registration in AssetReferenceRegistration::holders() {
                if let ReferenceScan::Resource { scan, .. } = registration.scan {
                    scan(self.runtime, &mut named);
                }
            }
        }
        if named.is_empty() {
            return Vec::new();
        }

        let mut seen = HashSet::new();
        let mut again = Vec::new();
        while let Some(NamedAsset { uuid, kind, .. }) = named.pop() {
            if !seen.insert((uuid, kind)) {
                continue;
            }
            if kind == <R::Source as Asset>::KIND
                && sources.contains(&uuid)
                && !copies.contains(&uuid)
            {
                again.push(uuid);
            }
            if let Some(binding) = AssetValueRegistration::of_kind(kind) {
                (binding.dependencies_of)(self.store, uuid, &mut named);
            }
        }
        again
    }

    /// Returns the stored sources the listed holders named since the last run.
    ///
    /// A component holder is read by its change ticks; a resource holder,
    /// which has none, is read whole.
    fn named_by_since(&self, holders: &[&'static str]) -> Vec<AssetUUID> {
        let mut named = Vec::new();
        for registration in AssetReferenceRegistration::holders() {
            if !holders.contains(&registration.holder) {
                continue;
            }
            match registration.scan {
                ReferenceScan::Component { read_changed, .. } => {
                    read_changed(self.world, self.since, &mut named)
                }
                ReferenceScan::Resource { scan, .. } => scan(self.runtime, &mut named),
            }
        }
        let sources = self.sources.read_recovered();
        named
            .into_iter()
            .filter(|asset| {
                asset.kind == <R::Source as Asset>::KIND && sources.contains(&asset.uuid)
            })
            .map(|asset| asset.uuid)
            .collect()
    }

    /// Returns every stored source the residency wants a copy of, for a resync.
    fn wanted_sources(&self) -> Vec<AssetUUID> {
        let stored: Vec<AssetUUID> = self.sources.read_recovered().keys().collect();
        match self.registration.wanted {
            Wanted::Named => {
                let named = NamedSet::scan(self.world, self.runtime, self.store);
                stored
                    .into_iter()
                    .filter(|uuid| named.names(*uuid, <R::Source as Asset>::KIND))
                    .collect()
            }
            Wanted::Dependency => stored
                .into_iter()
                .filter(|uuid| self.registration.wanted_as_dependency(self.store, *uuid))
                .collect(),
            Wanted::NamedBy(holders) => {
                let named = NamedSet::scan_holders(self.world, self.runtime, holders);
                stored
                    .into_iter()
                    .filter(|uuid| named.named_by(holders, *uuid, <R::Source as Asset>::KIND))
                    .collect()
            }
        }
    }

    /// Takes the copy of `uuid` out of the store, released at the next
    /// maintenance, with every copy made on it.
    fn retire(&self, uuid: &AssetUUID) {
        registration::retire_copy::<R>(self.store, *uuid);
    }

    /// Takes the copy of `uuid` off: its source went, or nothing wants it.
    ///
    /// Which source and form the copy is of is kept while a copy waits on it,
    /// so the source's arrival finds it again.
    fn take_off(&self, uuid: AssetUUID) {
        self.retire(&uuid);
        self.ledger.made.lock_recovered().forget(&uuid);
        self.ledger.in_flight.lock_recovered().remove(&uuid);
        self.ledger.bases.lock_recovered().remove(&uuid);
        self.ledger.failing.lock_recovered().remove(&uuid);
        self.ledger.stranded.lock_recovered().remove(&uuid);
        self.ledger.logged.lock_recovered().remove(&uuid);
        if !self.registration.wanted_as_dependency(self.store, uuid) {
            self.ledger.forms.lock_recovered().forget(uuid);
        }
    }
}

/// Appends what the references written since `since` name, building nothing.
pub fn named_since(world: &World, since: Tick, out: &mut Vec<NamedAsset>) {
    for registration in AssetReferenceRegistration::holders() {
        if let ReferenceScan::Component { read_changed, .. } = registration.scan {
            read_changed(world, since, out);
        }
    }
    declared_references_changed(world, since, out);
}

#[cfg(test)]
mod tests;
