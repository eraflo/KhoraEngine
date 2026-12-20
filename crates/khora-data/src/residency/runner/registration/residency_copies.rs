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

//! [`ResidencyCopies`]: a residency's copies and ledger, reached without its type.

use std::collections::HashMap;
use std::marker::PhantomData;

use khora_core::asset::{Asset, AssetHandle, AssetUUID};
use khora_core::residency::{Form, Residency};
use khora_core::sync::{LockExt, RwLockExt};
use khora_core::Runtime;

use super::ResidencyRegistration;
use super::{retire_copy, take_off, with_held};
use crate::assets::{ArrivalsRead, AssetStore, NamedSet};
use crate::residency::runner::{CopyPass, MadeOffFrame, MadeWith, ResidencyLedger, Wanted};

/// What the runner, the eviction and the other residencies do with one
/// residency's copies, without knowing its type.
///
/// Implemented once, for every residency, by the registration.
pub trait ResidencyCopies: Send + Sync {
    /// Releases the copies retired since the last maintenance; returns how many.
    fn free_retired(&self, runtime: &Runtime) -> usize;

    /// Returns the copies it holds that nothing wants, and forgets its pending copies nothing wants.
    ///
    /// A copy is wanted as its residency says, or as a copy depending on it
    /// holds it. A copy that waits or was refused, holds no room and that
    /// nothing wants is forgotten, with its hold on its dependencies: it is
    /// not a copy to free, and is not returned.
    fn unwanted(&self, runtime: &Runtime, named: &NamedSet) -> Vec<AssetUUID>;

    /// Takes off the copy of a uuid as a run takes a copy off, and releases it; returns whether a copy was held.
    ///
    /// The copies made on it are retired, and its filing in flight is
    /// forgotten: a copy landing for it is retired at the boundary.
    fn evict_copy(&self, runtime: &Runtime, uuid: AssetUUID) -> bool;

    /// Returns whether it holds a copy made from a source's uuid, in any form, held, in flight or kept superseded.
    fn holds_made_from(&self, store: &AssetStore, source: AssetUUID) -> bool;

    /// Returns whether every copy asked of a source, in any form, is held and current.
    ///
    /// None waits, was refused, is asked for its next run or is in flight.
    fn settled(&self, store: &AssetStore, source: AssetUUID) -> bool;

    /// Returns the generation of the copy the store holds for a uuid.
    fn copy_generation(&self, store: &AssetStore, uuid: AssetUUID) -> Option<u64>;

    /// Asks for the copy of a uuid, in the form of a label, a dependent residency waits for.
    ///
    /// A form derived from another on the runtime's device holds its base from now on.
    fn ask(&self, runtime: &Runtime, store: &AssetStore, uuid: AssetUUID, form: &'static str);

    /// Returns whether one of its copies, made or waiting, depends on a uuid.
    fn depends_on(&self, store: &AssetStore, uuid: AssetUUID) -> bool;

    /// Reads the arrivals of its copies for a reader.
    fn copy_arrivals(&self, store: &AssetStore, reader: &'static str) -> ArrivalsRead;

    /// Retires each of its copies made on the device copy of a dependency's uuid.
    fn unbind(&self, store: &AssetStore, dependency: AssetUUID);

    /// Returns whether one of its copies, held, in flight or superseded, was
    /// made with the copy of a uuid at a generation.
    fn made_with(&self, store: &AssetStore, dependency: AssetUUID, generation: u64) -> bool;

    /// Returns the generation of the copy of a uuid the store holds, if it was
    /// made from its source's present generation and is not being made again.
    fn current_copy(&self, store: &AssetStore, uuid: AssetUUID) -> Option<u64>;

    /// Returns whether the copy of a uuid is being made again off the frame,
    /// its last make not refused: a copy made on it waits for it.
    fn remaking(&self, store: &AssetStore, uuid: AssetUUID) -> bool;

    /// Asks again, on its next run, each of its copies linked to a uuid.
    fn wake(&self, store: &AssetStore, dependency: AssetUUID);

    /// Chains, in a pass, its copies linked to a copy the pass made: nothing
    /// for a residency made on the frame.
    fn chain(&self, store: &AssetStore, made: AssetUUID, pass: &mut CopyPass);
}

/// Whether a residency's copies are chained in its device's passes.
pub(in crate::residency::runner) trait Chaining<R> {
    /// Chains `R`'s copies linked to `made`, a copy the pass made.
    fn chain(store: &AssetStore, made: AssetUUID, pass: &mut CopyPass);
}

/// A residency made on the frame: nothing chained.
pub(in crate::residency::runner) struct OnTheFrame;

impl<R: Residency> Chaining<R> for OnTheFrame {
    fn chain(_: &AssetStore, _: AssetUUID, _: &mut CopyPass) {}
}

/// A residency made off the frame: its copies chained in its device's passes.
pub(in crate::residency::runner) struct OffTheFrame;

impl<R: MadeOffFrame> Chaining<R> for OffTheFrame {
    fn chain(store: &AssetStore, made: AssetUUID, pass: &mut CopyPass) {
        crate::residency::runner::off_frame::chain::<R>(store, made, pass);
    }
}

/// The copies of the residency `R`, chained as `C` says.
pub(in crate::residency::runner) struct Of<R, C>(PhantomData<fn() -> (R, C)>);

impl<R: Residency, C: Chaining<R> + 'static> Of<R, C> {
    /// The one value of `Of<R, C>`, as a registration holds it.
    pub(in crate::residency::runner) const COPIES: &'static dyn ResidencyCopies =
        &Of::<R, C>(PhantomData);
}

impl<R: Residency, C: Chaining<R> + 'static> ResidencyCopies for Of<R, C> {
    fn free_retired(&self, runtime: &Runtime) -> usize {
        let Some(store) = runtime.resources.get::<AssetStore>() else {
            return 0;
        };
        let Some(mut target) = R::target(runtime) else {
            return 0;
        };
        let ledger = store.ledger::<ResidencyLedger<R>>();
        let retired: Vec<AssetHandle<R::Resident>> =
            std::mem::take(&mut *ledger.releases.retired.lock_recovered());
        for copy in &retired {
            R::release(copy, &mut target);
        }

        // A superseded copy goes once no copy, of any residency, held, in flight
        // or itself superseded, was made with it: each residency counts its uses.
        // Releasing one takes its own uses away, so the superseded copies it was
        // made with (a derived form's base) are looked at again.
        let used = |uuid: AssetUUID, generation: u64| {
            ResidencyRegistration::named(R::NAME)
                .into_iter()
                .flat_map(ResidencyRegistration::depending_on)
                .any(|dependent| dependent.copies.made_with(store, uuid, generation))
        };
        let kept: HashMap<(AssetUUID, u64), MadeWith> = ledger
            .superseded()
            .into_iter()
            .map(|(uuid, generation, with)| ((uuid, generation), with))
            .collect();
        let mut look: Vec<(AssetUUID, u64)> = kept.keys().copied().collect();
        let mut released = 0;
        while let Some((uuid, generation)) = look.pop() {
            if used(uuid, generation) {
                continue;
            }
            let Some(copy) = ledger.release_superseded(uuid, generation) else {
                continue;
            };
            R::release(&copy, &mut target);
            released += 1;
            if let Some(with) = kept.get(&(uuid, generation)) {
                look.extend(with.iter().filter(|used| kept.contains_key(used)));
            }
        }
        retired.len() + released
    }

    fn unwanted(&self, runtime: &Runtime, named: &NamedSet) -> Vec<AssetUUID> {
        let Some(store) = runtime.resources.get::<AssetStore>() else {
            return Vec::new();
        };
        let Some(registration) = ResidencyRegistration::named(R::NAME) else {
            return Vec::new();
        };
        // A copy is wanted as its residency says, or as a copy depending on it.
        let wanted = |uuid: AssetUUID| {
            let kind = <R::Source as Asset>::KIND;
            let by_name = match registration.wanted {
                Wanted::Named => named.names(uuid, kind),
                // A copy held of what a pin names is kept as it is.
                Wanted::NamedBy(holders) => {
                    named.named_by(holders, uuid, kind) || named.pinned(uuid, kind)
                }
                Wanted::Dependency => false,
            };
            by_name || registration.wanted_as_dependency(store, uuid)
        };
        let ledger = store.ledger::<ResidencyLedger<R>>();
        let copies = store.store::<R::Resident>();

        // A copy that waits or was refused, holds no room and that nothing wants is
        // forgotten, and with it its hold on its dependencies.
        let pending: Vec<AssetUUID> = ledger.lineage.made.lock_recovered().pending().collect();
        let dropped: Vec<AssetUUID> = {
            let held = copies.read_recovered();
            pending
                .into_iter()
                .filter(|uuid| !held.contains(uuid) && !wanted(*uuid))
                .collect()
        };
        for uuid in &dropped {
            ledger.forget(uuid);
            ledger.lineage.forms.lock_recovered().forget(*uuid);
            ledger.lineage.bases.lock_recovered().remove(uuid);
            ledger.refusals.failing.lock_recovered().remove(uuid);
        }

        let held: Vec<AssetUUID> = copies.read_recovered().keys().collect();
        held.into_iter().filter(|uuid| !wanted(*uuid)).collect()
    }

    fn evict_copy(&self, runtime: &Runtime, uuid: AssetUUID) -> bool {
        let Some(store) = runtime.resources.get::<AssetStore>() else {
            return false;
        };
        let Some(registration) = ResidencyRegistration::named(R::NAME) else {
            return false;
        };
        let held = store
            .store::<R::Resident>()
            .read_recovered()
            .contains(&uuid);
        take_off::<R>(store, registration, uuid);
        // Taken off, it waits among the retired copies: released at once, as
        // the eviction frees it.
        if let Some(mut target) = R::target(runtime) {
            let ledger = store.ledger::<ResidencyLedger<R>>();
            let retired: Vec<AssetHandle<R::Resident>> =
                std::mem::take(&mut *ledger.releases.retired.lock_recovered());
            for copy in &retired {
                R::release(copy, &mut target);
            }
        }
        held
    }

    fn holds_made_from(&self, store: &AssetStore, source: AssetUUID) -> bool {
        let ledger = store.ledger::<ResidencyLedger<R>>();
        let mut copies = ledger.lineage.forms.lock_recovered().copies_of(source);
        copies.push(source);
        let held = {
            let held = store.store::<R::Resident>();
            let held = held.read_recovered();
            copies.iter().any(|copy| held.contains(copy))
        };
        held || {
            let in_flight = ledger.off_frame.in_flight.lock_recovered();
            copies.iter().any(|copy| in_flight.contains_key(copy))
        } || {
            let superseded = ledger.releases.superseded.lock_recovered();
            superseded.iter().any(|kept| copies.contains(&kept.uuid))
        }
    }

    fn settled(&self, store: &AssetStore, source: AssetUUID) -> bool {
        let ledger = store.ledger::<ResidencyLedger<R>>();
        let mut copies = ledger.lineage.forms.lock_recovered().copies_of(source);
        copies.push(source);
        copies.into_iter().all(|copy| {
            let held = self.copy_generation(store, copy).is_some();
            let made = ledger.lineage.made.lock_recovered().with_of(&copy);
            let waiting = ledger.is_waiting(&copy);
            let refused = ledger.refusals.failing.lock_recovered().contains(&copy);
            let asked = ledger.next_run.asked.lock_recovered().contains(&copy);
            let in_flight = ledger
                .off_frame
                .in_flight
                .lock_recovered()
                .contains_key(&copy);
            if !held && made.is_none() && !waiting && !refused && !asked && !in_flight {
                // Never asked of this residency.
                return true;
            }
            held && !waiting
                && !refused
                && !asked
                && self.current_copy(store, copy).is_some()
                && made.is_some_and(|with| with_held(store, &with, R::NAME))
        })
    }

    fn copy_generation(&self, store: &AssetStore, uuid: AssetUUID) -> Option<u64> {
        store
            .store::<R::Resident>()
            .read_recovered()
            .generation(&uuid)
    }

    fn ask(&self, runtime: &Runtime, store: &AssetStore, uuid: AssetUUID, form: &'static str) {
        let Some(form) = <R::Form as Form>::ALL
            .iter()
            .copied()
            .find(|known| known.label() == form)
        else {
            log::warn!("`{}` has no form `{form}`, asked of {uuid}", R::NAME);
            return;
        };
        let ledger = store.ledger::<ResidencyLedger<R>>();
        let copy = ledger.lineage.forms.lock_recovered().insert(uuid, form);
        if let Some(base) = R::derives(form, runtime) {
            ledger
                .lineage
                .bases
                .lock_recovered()
                .insert(copy, AssetUUID::form_of(uuid, base.label()));
        }
        ledger.next_run.asked.lock_recovered().insert(copy);
    }

    fn depends_on(&self, store: &AssetStore, uuid: AssetUUID) -> bool {
        store.ledger::<ResidencyLedger<R>>().depends_on(&uuid)
    }

    fn copy_arrivals(&self, store: &AssetStore, reader: &'static str) -> ArrivalsRead {
        store
            .store::<R::Resident>()
            .read_recovered()
            .arrivals(reader)
    }

    fn unbind(&self, store: &AssetStore, dependency: AssetUUID) {
        let bound: Vec<AssetUUID> = store
            .ledger::<ResidencyLedger<R>>()
            .lineage
            .made
            .lock_recovered()
            .dependents_of(&dependency)
            .collect();
        for uuid in bound {
            retire_copy::<R>(store, uuid);
        }
    }

    fn made_with(&self, store: &AssetStore, dependency: AssetUUID, generation: u64) -> bool {
        store
            .ledger::<ResidencyLedger<R>>()
            .made_with(dependency, generation)
    }

    fn current_copy(&self, store: &AssetStore, uuid: AssetUUID) -> Option<u64> {
        let ledger = store.ledger::<ResidencyLedger<R>>();
        if ledger
            .off_frame
            .in_flight
            .lock_recovered()
            .contains_key(&uuid)
        {
            return None;
        }
        let copy = self.copy_generation(store, uuid)?;
        let (source, _) = ledger.lineage.forms.lock_recovered().resolve(uuid);
        let source = store
            .store::<R::Source>()
            .read_recovered()
            .generation(&source)?;
        let made_from = ledger.lineage.made.lock_recovered().source_of(&uuid);
        (made_from == Some(source)).then_some(copy)
    }

    fn remaking(&self, store: &AssetStore, uuid: AssetUUID) -> bool {
        store.ledger::<ResidencyLedger<R>>().remaking(&uuid)
    }

    fn wake(&self, store: &AssetStore, dependency: AssetUUID) {
        let ledger = store.ledger::<ResidencyLedger<R>>();
        let woken: Vec<AssetUUID> = ledger
            .lineage
            .made
            .lock_recovered()
            .dependents_of(&dependency)
            .collect();
        ledger.next_run.asked.lock_recovered().extend(woken);
    }

    fn chain(&self, store: &AssetStore, made: AssetUUID, pass: &mut CopyPass) {
        C::chain(store, made, pass);
    }
}
