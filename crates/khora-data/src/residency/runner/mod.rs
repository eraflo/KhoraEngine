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
mod ledger;
mod making;
mod off_frame;
mod registration;
mod wanted;

use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, RwLock};

use khora_core::asset::{Asset, AssetHandle, AssetUUID, NamedAsset};
use khora_core::event::Channel;
use khora_core::lane::OutputDeck;
use khora_core::residency::{Form, Needed, Residency, ResidencyError};
use khora_core::sync::{LockExt, RwLockExt};
use khora_core::Runtime;

use ledger::Superseded;
pub use ledger::{MadeFrom, MadeWith, ResidencyLedger};
pub use off_frame::{
    take_in_copies, ChainedRequests, Copies, CopyDevice, CopyPass, CopyRequest, LandedTickets,
    MadeCopy, MadeOffFrame, PendingCopies, Ticket, COPY_BACKLOG,
};
pub(crate) use off_frame::{RequestHold, RequestsOut};
pub use registration::{ResidencyCopies, ResidencyRegistration};
pub use wanted::Wanted;

use making::Making;

use crate::assets::{
    declared_references_changed, ArrivalKind, ArrivalsRead, AssetReferenceRegistration, AssetStore,
    AssetValueRegistration, Assets, Followed, NamedSet, ReferenceScan, Restores, SharedNamedIndex,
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
        let mut named_by: Option<Arc<NamedSet>> = None;
        // The copies put back behind their base form this run, each once.
        let mut behind_base = HashSet::new();
        while let Some(uuid) = queue.pop_front() {
            let (source_uuid, form) = self.ledger.lineage.forms.lock_recovered().resolve(uuid);
            let (source, shed, generation) = {
                let sources = self.sources.read_recovered();
                (
                    sources.get(&source_uuid).cloned(),
                    sources.is_shed(&source_uuid),
                    sources.generation(&source_uuid),
                )
            };
            let Some(generation) = generation else {
                self.take_off(uuid);
                continue;
            };
            if !self.wanted(uuid, source_uuid, form, &mut named_by) {
                self.leave_unwanted(uuid, generation);
                continue;
            }
            let Some(source) = source.filter(|_| !shed) else {
                self.while_shed(uuid, source_uuid, generation);
                continue;
            };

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
                self.ledger
                    .lineage
                    .bases
                    .lock_recovered()
                    .insert(uuid, base_copy);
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
                        self.registration.copies.ask(
                            self.runtime,
                            self.store,
                            source_uuid,
                            base.label(),
                        );
                        missing = true;
                        if behind_base.insert(uuid) {
                            queue.push_front(uuid);
                            queue.push_front(base_copy);
                        }
                    }
                }
            } else {
                self.ledger.lineage.bases.lock_recovered().remove(&uuid);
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
                            maker
                                .copies
                                .ask(self.runtime, self.store, dependency, label);
                            missing = true;
                        }
                    }
                }
            }
            if missing {
                self.retire(&uuid);
                self.ledger.record_waiting(uuid, linked);
                // A copy chained on a dependency not landed yet stays in flight:
                // it lands with that dependency.
                let chained = self
                    .ledger
                    .off_frame
                    .in_flight
                    .lock_recovered()
                    .get(&uuid)
                    .is_some_and(|(_, with)| {
                        with.iter()
                            .any(|(_, generation)| Ticket::in_place_of(*generation).is_some())
                    });
                if !chained {
                    self.ledger.take_in_flight(&uuid);
                }
                continue;
            }
            if stale {
                // The copy held, if any, stays bound until the dependency's pass
                // or arrival remakes it. A dependency whose last make was refused
                // is not being made again: the copies held are what is drawn.
                if !self.copies.read_recovered().contains(&uuid) {
                    self.ledger.record_waiting(uuid, linked);
                }
                continue;
            }
            if self
                .ledger
                .lineage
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
                Some(base) => R::derive(source_uuid, base, form, target),
                None => R::make(source_uuid, &source, form, target),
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
                    // The copies asleep hold room the device lacks: they go
                    // first, so the room is given back to what is wanted.
                    self.free_unwanted(target);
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
        self.ledger.refusals.log_once(uuid, generation, refusal);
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
            .off_frame
            .in_flight
            .lock_recovered()
            .get(&uuid)
            .is_some_and(|(filed, filed_with)| *filed == generation && *filed_with == with);
        if filed {
            return;
        }
        let hold = self.ledger.off_frame.out.hold(with.clone());
        if !filing(uuid, generation, with.clone(), hold, base) {
            self.ledger.lineage.made.lock_recovered().refuse(uuid);
            return;
        }
        self.ledger.file_in_flight(uuid, generation, with);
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
            let mut made = self.ledger.lineage.made.lock_recovered();
            made.take_refused().into_iter().for_each(&mut push);
        }
        let asked = std::mem::take(&mut *self.ledger.next_run.asked.lock_recovered());
        asked.into_iter().for_each(&mut push);

        // The sources that landed, were replaced or went.
        let read = self.sources.read_recovered().arrivals(R::NAME);
        match read {
            ArrivalsRead::Since(arrivals) => {
                let forms = self.ledger.lineage.forms.lock_recovered();
                // A source shed keeps its value: its copies are left as they are.
                let woken: Vec<AssetUUID> = arrivals
                    .iter()
                    .filter(|arrival| arrival.kind != ArrivalKind::Shed)
                    .flat_map(|arrival| {
                        std::iter::once(arrival.uuid).chain(forms.copies_of(arrival.uuid))
                    })
                    .collect();
                drop(forms);
                woken.into_iter().for_each(&mut push);
            }
            ArrivalsRead::Resync => {
                self.wanted_sources().into_iter().for_each(&mut push);
                let forms: Vec<AssetUUID> = self.ledger.lineage.forms.lock_recovered().every_copy();
                forms.into_iter().for_each(&mut push);
                let held: Vec<AssetUUID> = self.copies.read_recovered().keys().collect();
                held.into_iter().for_each(&mut push);
                let known: Vec<AssetUUID> =
                    self.ledger.lineage.made.lock_recovered().known().collect();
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
                    let made = self.ledger.lineage.made.lock_recovered();
                    let woken: Vec<AssetUUID> = arrivals
                        .iter()
                        .flat_map(|arrival| made.dependents_of(&arrival.uuid))
                        .collect();
                    drop(made);
                    woken.into_iter().for_each(&mut push);
                }
                ArrivalsRead::Resync => {
                    let linked: Vec<AssetUUID> =
                        self.ledger.lineage.made.lock_recovered().linked().collect();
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
        // Every copy's source is stored or shed once the arrivals are read: fewer
        // copies than sources means a source to make. One missed for a frame is
        // found on the next, the resources read again while it lacks its copy.
        let sources = self.sources.read_recovered();
        let copies = self.copies.read_recovered();
        if copies.len() < sources.len() + sources.shed_keys().count() {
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
            if kind == <R::Source as Asset>::KIND && sources.knows(&uuid) && !copies.contains(&uuid)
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
            .filter(|asset| asset.kind == <R::Source as Asset>::KIND && sources.knows(&asset.uuid))
            .map(|asset| asset.uuid)
            .collect()
    }

    /// Returns every stored source the residency wants a copy of, for a resync.
    fn wanted_sources(&self) -> Vec<AssetUUID> {
        let stored: Vec<AssetUUID> = {
            let sources = self.sources.read_recovered();
            sources.keys().chain(sources.shed_keys()).collect()
        };
        match self.registration.wanted {
            Wanted::Named => {
                let named = self.named();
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
                let named = self.named();
                let kind = <R::Source as Asset>::KIND;
                let copies = self.copies.read_recovered();
                stored
                    .into_iter()
                    .filter(|uuid| {
                        named.named_by(holders, *uuid, kind)
                            || (named.pinned(*uuid, kind) && copies.contains(uuid))
                    })
                    .collect()
            }
        }
    }

    /// Takes the copy of `uuid` out of the store, released at the next
    /// maintenance, with every copy made on it.
    fn retire(&self, uuid: &AssetUUID) {
        registration::retire_copy::<R>(self.store, *uuid);
    }

    /// Returns whether the copy `uuid` (the `form` of `source_uuid`) is wanted:
    /// its source named as the residency says, or a copy depending on it.
    ///
    /// What the listed holders name is read once a run, into `named_by`.
    fn wanted(
        &self,
        uuid: AssetUUID,
        source_uuid: AssetUUID,
        form: R::Form,
        named_by: &mut Option<Arc<NamedSet>>,
    ) -> bool {
        let by_name = form == <R::Form as Form>::BASE
            && match self.registration.wanted {
                Wanted::Named => true,
                Wanted::NamedBy(holders) => {
                    let named = named_by.get_or_insert_with(|| self.named());
                    let kind = <R::Source as Asset>::KIND;
                    // A pin keeps a copy held; it makes none.
                    named.named_by(holders, source_uuid, kind)
                        || (named.pinned(source_uuid, kind)
                            && self.copies.read_recovered().contains(&uuid))
                }
                Wanted::Dependency => false,
            };
        by_name || self.registration.wanted_as_dependency(self.store, uuid)
    }

    /// Keeps the copy of `uuid`, whose source `source_uuid` is shed at
    /// `generation`, or asks the source back to make it.
    ///
    /// A copy held and current needs nothing. Any other waits for the source
    /// to be restored, the copy held kept meanwhile: its arrival wakes it.
    fn while_shed(&self, uuid: AssetUUID, source_uuid: AssetUUID, generation: u64) {
        let made = {
            let made = self.ledger.lineage.made.lock_recovered();
            (made.source_of(&uuid) == Some(generation))
                .then(|| made.with_of(&uuid))
                .flatten()
        };
        let current = self.copies.read_recovered().contains(&uuid)
            && made.is_some_and(|with| registration::with_held(self.store, &with, R::NAME));
        if !current {
            self.store
                .ledger::<Restores>()
                .request(source_uuid, <R::Source as Asset>::KIND);
        }
    }

    /// Leaves the copy of `uuid`, which nothing wants, asleep or takes it off.
    ///
    /// A copy held and current, made from its source's present generation
    /// `generation` and from the dependencies' copies held now, sleeps, freed
    /// by the eviction once it has slept long enough. Any other would go stale
    /// unseen, nothing asking it again, and is taken off.
    fn leave_unwanted(&self, uuid: AssetUUID, generation: u64) {
        let made = {
            let made = self.ledger.lineage.made.lock_recovered();
            (made.source_of(&uuid) == Some(generation))
                .then(|| made.with_of(&uuid))
                .flatten()
        };
        let asleep = self.copies.read_recovered().contains(&uuid)
            && made.is_some_and(|with| registration::with_held(self.store, &with, R::NAME));
        if !asleep {
            self.take_off(uuid);
        }
    }

    /// Returns what the world and the runtime name, closed over the store, as the store's index keeps it.
    fn named(&self) -> Arc<NamedSet> {
        self.store
            .ledger::<SharedNamedIndex>()
            .named(self.world, self.runtime, self.store)
    }

    /// Takes off and releases every copy of `R` held that nothing wants.
    ///
    /// Run when the target refused a copy for lack of room: the copies asleep
    /// are what holds it. Each is taken off as the eviction takes one off.
    fn free_unwanted(&self, target: &mut R::Target<'_>) {
        let named = match self.registration.wanted {
            Wanted::Named | Wanted::NamedBy(_) => self.named(),
            Wanted::Dependency => Arc::default(),
        };
        let unwanted = self.registration.copies.unwanted(self.runtime, &named);
        if unwanted.is_empty() {
            return;
        }
        // Only the copies taken off here are released on the frame: one
        // retired before waits for the maintenance, after the render.
        let before = self.ledger.releases.retired.lock_recovered().len();
        for uuid in unwanted {
            self.take_off(uuid);
        }
        let taken: Vec<AssetHandle<R::Resident>> = {
            let mut retired = self.ledger.releases.retired.lock_recovered();
            let at = before.min(retired.len());
            retired.split_off(at)
        };
        for copy in &taken {
            R::release(copy, target);
        }
    }

    /// Takes the copy of `uuid` off: its source went, or nothing wants it.
    fn take_off(&self, uuid: AssetUUID) {
        registration::take_off::<R>(self.store, self.registration, uuid);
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
