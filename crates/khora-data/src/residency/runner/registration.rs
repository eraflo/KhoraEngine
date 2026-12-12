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

//! [`ResidencyRegistration`]: a residency, as the runner and the eviction reach it without its type.

use khora_core::asset::{Asset, AssetHandle, AssetKind, AssetUUID};
use khora_core::residency::{Form, Residency};
use khora_core::sync::{LockExt, RwLockExt};
use khora_core::Runtime;

use super::{CopyPass, MadeOffFrame, MadeWith, ResidencyLedger, Superseded, Wanted};
use crate::assets::{ArrivalsRead, AssetStore, NamedSet};

/// A residency, registered by [`register_residency!`](crate::register_residency).
///
/// Each function reaches the residency's copies and ledger in the asset store.
pub struct ResidencyRegistration {
    /// The residency's name: its `DataSystem`'s.
    pub name: &'static str,
    /// The kind of asset it makes copies of.
    pub source_kind: AssetKind,
    /// Which sources it makes a copy of.
    pub wanted: Wanted,
    /// The residencies it runs after: those its sources' dependencies are made by.
    pub after: &'static [&'static str],
    /// Releases the copies retired since the last maintenance; returns how many.
    pub free_retired: fn(&Runtime) -> usize,
    /// Releases at most `budget` copies nothing wants any more; returns how many.
    pub evict: fn(&Runtime, &NamedSet, usize) -> usize,
    /// Returns the generation of the copy the store holds for a uuid.
    pub copy_generation: fn(&AssetStore, AssetUUID) -> Option<u64>,
    /// Asks for the copy of a uuid, in the form of a label, a dependent residency waits for.
    pub ask: fn(&AssetStore, AssetUUID, &'static str),
    /// Returns whether one of its copies, made or waiting, depends on a uuid.
    pub depends_on: fn(&AssetStore, AssetUUID) -> bool,
    /// Reads the arrivals of its copies for a reader.
    pub copy_arrivals: fn(&AssetStore, &'static str) -> ArrivalsRead,
    /// Retires each of its copies made on the device copy of a dependency's uuid.
    pub unbind: fn(&AssetStore, AssetUUID),
    /// Returns whether one of its copies, held, in flight or superseded, was
    /// made with the copy of a uuid at a generation.
    pub made_with: fn(&AssetStore, AssetUUID, u64) -> bool,
    /// Returns the generation of the copy of a uuid the store holds, if it was
    /// made from its source's present generation and is not being made again.
    pub current_copy: fn(&AssetStore, AssetUUID) -> Option<u64>,
    /// Returns whether the copy of a uuid is being made again off the frame,
    /// its last make not refused: a copy made on it waits for it.
    pub remaking: fn(&AssetStore, AssetUUID) -> bool,
    /// Asks again, on its next run, each of its copies linked to a uuid.
    pub wake: fn(&AssetStore, AssetUUID),
    /// Chains, in a pass, its copies linked to a copy the pass made; `None`
    /// for a residency made on the frame.
    pub chain: Option<fn(&AssetStore, AssetUUID, &mut CopyPass)>,
}

inventory::collect!(ResidencyRegistration);

impl ResidencyRegistration {
    /// Returns the registration of `R`, making copies of what `wanted` says, after `after`.
    pub const fn of<R: Residency>(wanted: Wanted, after: &'static [&'static str]) -> Self {
        Self {
            name: R::NAME,
            source_kind: <R::Source as Asset>::KIND,
            wanted,
            after,
            free_retired: free_retired::<R>,
            evict: evict::<R>,
            copy_generation: copy_generation::<R>,
            ask: ask::<R>,
            depends_on: depends_on::<R>,
            copy_arrivals: copy_arrivals::<R>,
            unbind: unbind::<R>,
            made_with: made_with::<R>,
            current_copy: current_copy::<R>,
            remaking: remaking::<R>,
            wake: wake::<R>,
            chain: None,
        }
    }

    /// Returns the registration of `R`, made off the frame, chaining its copies in its device's passes.
    pub const fn of_off_frame<R: MadeOffFrame>(
        wanted: Wanted,
        after: &'static [&'static str],
    ) -> Self {
        Self {
            chain: Some(super::chain::chain::<R>),
            ..Self::of::<R>(wanted, after)
        }
    }

    /// Returns every registered residency, each after those it runs after.
    pub fn in_order() -> Vec<&'static Self> {
        let mut order: Vec<&'static Self> = Vec::new();
        let mut left: Vec<&'static Self> = inventory::iter::<Self>.into_iter().collect();
        left.sort_by_key(|registration| registration.name);
        while !left.is_empty() {
            let before = left.len();
            left.retain(|registration| {
                let ready = registration
                    .after
                    .iter()
                    .all(|name| order.iter().any(|placed| placed.name == *name) || !left_has(name));
                if ready {
                    order.push(registration);
                }
                !ready
            });
            if left.len() == before {
                // A cycle of `after`: the rest keep their name order.
                order.append(&mut left);
            }
        }
        order
    }

    /// Returns the registration named `name`.
    pub fn named(name: &str) -> Option<&'static Self> {
        inventory::iter::<Self>
            .into_iter()
            .find(|registration| registration.name == name)
    }

    /// Returns the residency that makes the copies other residencies depend on, for `kind`.
    pub fn dependency_of_kind(kind: AssetKind) -> Option<&'static Self> {
        inventory::iter::<Self>.into_iter().find(|registration| {
            registration.wanted == Wanted::Dependency && registration.source_kind == kind
        })
    }

    /// Returns the residencies whose copies may depend on another's: every one.
    ///
    /// What a copy depends on is what its residency `needs`, whatever `after`
    /// says: `after` only orders the runs. A residency depends on itself when
    /// one of its forms is derived from another form of the same source.
    pub fn dependents() -> impl Iterator<Item = &'static Self> {
        inventory::iter::<Self>.into_iter()
    }

    /// Returns whether a residency depending on this one wants the copy of `uuid`.
    pub fn wanted_as_dependency(&self, store: &AssetStore, uuid: AssetUUID) -> bool {
        let _ = self;
        Self::dependents().any(|dependent| (dependent.depends_on)(store, uuid))
    }
}

/// Returns whether a registered residency is named `name`.
fn left_has(name: &str) -> bool {
    ResidencyRegistration::named(name).is_some()
}

/// Takes the copy of `uuid` out of the store, released at the next maintenance.
///
/// Every copy made on it is retired with it, at once: none is left bound to a
/// copy the maintenance releases, whether or not its residency runs this frame.
pub(super) fn retire_copy<R: Residency>(store: &AssetStore, uuid: AssetUUID) {
    let stale = store.store::<R::Resident>().write_recovered().remove(&uuid);
    if let Some(stale) = stale {
        retire_taken::<R>(store, uuid, stale);
    }
}

/// Stores `copy` as the copy of `uuid`, made from its source at `generation` with `with`; returns the generation it landed with.
///
/// The copy it replaces is superseded, not retired: the copies made with it
/// stay in the store, bound to it, until they are made again, which its
/// replacement's arrival asks.
pub(super) fn replace_copy<R: Residency>(
    store: &AssetStore,
    uuid: AssetUUID,
    copy: AssetHandle<R::Resident>,
    generation: u64,
    with: MadeWith,
) -> u64 {
    let ledger = store.ledger::<ResidencyLedger<R>>();
    let (stale, landed) = {
        let copies = store.store::<R::Resident>();
        let mut copies = copies.write_recovered();
        let stale_generation = copies.generation(&uuid);
        let stale = copies.remove(&uuid);
        copies.insert(uuid, copy);
        (
            stale.zip(stale_generation),
            copies.generation(&uuid).unwrap_or_default(),
        )
    };
    ledger.failing.lock_recovered().remove(&uuid);
    let mut made = ledger.made.lock_recovered();
    if let Some((stale, stale_generation)) = stale {
        let stale_with = made.with_of(&uuid).unwrap_or_default();
        ledger.superseded.lock_recovered().push(Superseded {
            uuid,
            generation: stale_generation,
            copy: stale,
            with: stale_with,
        });
    }
    made.made(uuid, generation, with);
    landed
}

/// Queues `stale`, the copy of `uuid` just taken out of the store, and retires the copies made on it.
pub(super) fn retire_taken<R: Residency>(
    store: &AssetStore,
    uuid: AssetUUID,
    stale: AssetHandle<R::Resident>,
) {
    store
        .ledger::<ResidencyLedger<R>>()
        .retired
        .lock_recovered()
        .push(stale);
    for dependent in ResidencyRegistration::dependents() {
        (dependent.unbind)(store, uuid);
    }
}

fn unbind<R: Residency>(store: &AssetStore, dependency: AssetUUID) {
    let bound: Vec<AssetUUID> = store
        .ledger::<ResidencyLedger<R>>()
        .made
        .lock_recovered()
        .dependents_of(&dependency)
        .collect();
    for uuid in bound {
        retire_copy::<R>(store, uuid);
    }
}

fn free_retired<R: Residency>(runtime: &Runtime) -> usize {
    let Some(store) = runtime.resources.get::<AssetStore>() else {
        return 0;
    };
    let Some(mut target) = R::target(runtime) else {
        return 0;
    };
    let ledger = store.ledger::<ResidencyLedger<R>>();
    let retired: Vec<AssetHandle<R::Resident>> =
        std::mem::take(&mut *ledger.retired.lock_recovered());
    for copy in &retired {
        R::release(copy, &mut target);
    }

    // A superseded copy goes once no copy was made with it: none held or in
    // flight, of any residency, and none of the superseded copies kept here,
    // which are looked at again once one is released (a derived form's base).
    let mut kept = std::mem::take(&mut *ledger.superseded.lock_recovered());
    let mut released = 0;
    loop {
        let free = kept.iter().position(|candidate| {
            !kept
                .iter()
                .any(|other| other.made_with(candidate.uuid, candidate.generation))
                && !ResidencyRegistration::dependents().any(|dependent| {
                    (dependent.made_with)(store, candidate.uuid, candidate.generation)
                })
        });
        let Some(free) = free else {
            break;
        };
        let copy = kept.swap_remove(free);
        R::release(&copy.copy, &mut target);
        released += 1;
    }
    ledger.superseded.lock_recovered().extend(kept);
    retired.len() + released
}

fn made_with<R: Residency>(store: &AssetStore, dependency: AssetUUID, generation: u64) -> bool {
    store
        .ledger::<ResidencyLedger<R>>()
        .made_with(dependency, generation)
}

fn evict<R: Residency>(runtime: &Runtime, named: &NamedSet, budget: usize) -> usize {
    let Some(store) = runtime.resources.get::<AssetStore>() else {
        return 0;
    };
    let Some(registration) = ResidencyRegistration::named(R::NAME) else {
        return 0;
    };
    // A copy is wanted as its residency says, or as a copy depending on it.
    let wanted = |uuid: AssetUUID| {
        (registration.wanted == Wanted::Named && named.names(uuid, <R::Source as Asset>::KIND))
            || registration.wanted_as_dependency(store, uuid)
    };
    let ledger = store.ledger::<ResidencyLedger<R>>();
    let copies = store.store::<R::Resident>();

    // A copy that waits or was refused, holds no room and that nothing wants is
    // forgotten, outside the budget, and with it its hold on its dependencies.
    let pending: Vec<AssetUUID> = ledger.made.lock_recovered().pending().collect();
    let dropped: Vec<AssetUUID> = {
        let held = copies.read_recovered();
        pending
            .into_iter()
            .filter(|uuid| !held.contains(uuid) && !wanted(*uuid))
            .collect()
    };
    if !dropped.is_empty() {
        let mut made = ledger.made.lock_recovered();
        let mut forms = ledger.forms.lock_recovered();
        let mut bases = ledger.bases.lock_recovered();
        let mut failing = ledger.failing.lock_recovered();
        for uuid in &dropped {
            made.forget(uuid);
            forms.forget(*uuid);
            bases.remove(uuid);
            failing.remove(uuid);
        }
    }

    if budget == 0 {
        return 0;
    }
    let unwanted: Vec<AssetUUID> = copies
        .read_recovered()
        .keys()
        .filter(|uuid| !wanted(*uuid))
        .take(budget)
        .collect();
    if unwanted.is_empty() {
        return 0;
    }
    let Some(mut target) = R::target(runtime) else {
        return 0;
    };
    let mut evicted = 0;
    for uuid in unwanted {
        let copy = copies.write_recovered().remove(&uuid);
        ledger.made.lock_recovered().forget(&uuid);
        ledger.forms.lock_recovered().forget(uuid);
        ledger.bases.lock_recovered().remove(&uuid);
        ledger.failing.lock_recovered().remove(&uuid);
        if let Some(copy) = copy {
            R::release(&copy, &mut target);
            evicted += 1;
        }
    }
    evicted
}

fn current_copy<R: Residency>(store: &AssetStore, uuid: AssetUUID) -> Option<u64> {
    let ledger = store.ledger::<ResidencyLedger<R>>();
    if ledger.in_flight.lock_recovered().contains_key(&uuid) {
        return None;
    }
    let copy = copy_generation::<R>(store, uuid)?;
    let (source, _) = ledger.forms.lock_recovered().resolve(uuid);
    let source = store
        .store::<R::Source>()
        .read_recovered()
        .generation(&source)?;
    let made_from = ledger.made.lock_recovered().source_of(&uuid);
    (made_from == Some(source)).then_some(copy)
}

fn wake<R: Residency>(store: &AssetStore, dependency: AssetUUID) {
    let ledger = store.ledger::<ResidencyLedger<R>>();
    let woken: Vec<AssetUUID> = ledger
        .made
        .lock_recovered()
        .dependents_of(&dependency)
        .collect();
    ledger.asked.lock_recovered().extend(woken);
}

/// Wakes every copy linked to the copy of `uuid`, whose make the device refused.
///
/// A copy waiting for that copy to be made again is made on the one held: a
/// refusal brings no arrival to wake it.
pub(super) fn wake_dependents(store: &AssetStore, uuid: AssetUUID) {
    for dependent in ResidencyRegistration::dependents() {
        (dependent.wake)(store, uuid);
    }
}

fn remaking<R: Residency>(store: &AssetStore, uuid: AssetUUID) -> bool {
    store.ledger::<ResidencyLedger<R>>().remaking(&uuid)
}

fn copy_generation<R: Residency>(store: &AssetStore, uuid: AssetUUID) -> Option<u64> {
    store
        .store::<R::Resident>()
        .read_recovered()
        .generation(&uuid)
}

fn ask<R: Residency>(store: &AssetStore, uuid: AssetUUID, form: &'static str) {
    let Some(form) = <R::Form as Form>::ALL
        .iter()
        .copied()
        .find(|known| known.label() == form)
    else {
        log::warn!("`{}` has no form `{form}`, asked of {uuid}", R::NAME);
        return;
    };
    let ledger = store.ledger::<ResidencyLedger<R>>();
    let copy = ledger.forms.lock_recovered().insert(uuid, form);
    ledger.asked.lock_recovered().insert(copy);
}

fn depends_on<R: Residency>(store: &AssetStore, uuid: AssetUUID) -> bool {
    store.ledger::<ResidencyLedger<R>>().depends_on(&uuid)
}

fn copy_arrivals<R: Residency>(store: &AssetStore, reader: &'static str) -> ArrivalsRead {
    store
        .store::<R::Resident>()
        .read_recovered()
        .arrivals(reader)
}

#[cfg(test)]
mod tests {
    use super::ResidencyRegistration;
    use crate::residency::{MeshOnGpu, Wanted};

    #[test]
    fn of_off_frame_chains_and_of_does_not() {
        let off_frame = ResidencyRegistration::of_off_frame::<MeshOnGpu>(Wanted::Named, &[]);
        let on_frame = ResidencyRegistration::of::<MeshOnGpu>(Wanted::Named, &[]);
        assert!(
            off_frame.chain.is_some(),
            "a residency made off the frame chains nothing"
        );
        assert!(
            on_frame.chain.is_none(),
            "a residency made on the frame chains"
        );
        assert_eq!(off_frame.name, on_frame.name);
    }
}
