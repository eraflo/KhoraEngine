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
use khora_core::lane::Lease;
use khora_core::residency::{CopyTarget, Residency, ResidencyError};
use khora_core::sync::{LockExt, RwLockExt};
use khora_core::Runtime;

use super::made_copy::Outcome;
use super::{CopyRequest, MadeCopy, ResidencyLedger, Wanted};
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
    /// Asks for the copy of a uuid a dependent residency waits for.
    pub ask: fn(&AssetStore, AssetUUID),
    /// Returns whether one of its copies, made or waiting, depends on a uuid.
    pub depends_on: fn(&AssetStore, AssetUUID) -> bool,
    /// Reads the arrivals of its copies for a reader.
    pub copy_arrivals: fn(&AssetStore, &'static str) -> ArrivalsRead,
    /// Retires each of its copies made on the device copy of a dependency's uuid.
    pub unbind: fn(&AssetStore, AssetUUID),
    /// Makes the copy a request names, off the frame, on a copy target.
    ///
    /// The copy is staged under the lease returned, which holds while the
    /// source is at the request's generation; a panic of the make is a refusal.
    pub make_off_frame: fn(&AssetStore, &CopyTarget<'_>, CopyRequest) -> (MadeCopy, Option<Lease>),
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
            make_off_frame: make_off_frame::<R>,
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

    /// Returns the residencies whose copies may depend on this one's: every other one.
    ///
    /// What a copy depends on is its source's dependencies, whatever `after`
    /// says: `after` only orders the runs.
    pub fn dependents(&self) -> impl Iterator<Item = &'static Self> + '_ {
        inventory::iter::<Self>
            .into_iter()
            .filter(|registration| registration.name != self.name)
    }

    /// Returns whether a residency depending on this one wants the copy of `uuid`.
    pub fn wanted_as_dependency(&self, store: &AssetStore, uuid: AssetUUID) -> bool {
        self.dependents()
            .any(|dependent| (dependent.depends_on)(store, uuid))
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
    if let Some(registration) = ResidencyRegistration::named(R::NAME) {
        for dependent in registration.dependents() {
            (dependent.unbind)(store, uuid);
        }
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
    let retired: Vec<AssetHandle<R::Resident>> = std::mem::take(
        &mut *store
            .ledger::<ResidencyLedger<R>>()
            .retired
            .lock_recovered(),
    );
    for copy in &retired {
        R::release(copy, &mut target);
    }
    retired.len()
}

fn evict<R: Residency>(runtime: &Runtime, named: &NamedSet, budget: usize) -> usize {
    let Some(store) = runtime.resources.get::<AssetStore>() else {
        return 0;
    };
    let Some(registration) = ResidencyRegistration::named(R::NAME) else {
        return 0;
    };
    let wanted = |uuid: AssetUUID| match registration.wanted {
        Wanted::Named => named.names(uuid, <R::Source as Asset>::KIND),
        Wanted::Dependency => registration.wanted_as_dependency(store, uuid),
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
        dropped.iter().for_each(|uuid| made.forget(uuid));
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
        if let Some(copy) = copy {
            R::release(&copy, &mut target);
            evicted += 1;
        }
    }
    evicted
}

fn copy_generation<R: Residency>(store: &AssetStore, uuid: AssetUUID) -> Option<u64> {
    store
        .store::<R::Resident>()
        .read_recovered()
        .generation(&uuid)
}

fn ask<R: Residency>(store: &AssetStore, uuid: AssetUUID) {
    store
        .ledger::<ResidencyLedger<R>>()
        .asked
        .lock_recovered()
        .insert(uuid);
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

fn make_off_frame<R: Residency>(
    store: &AssetStore,
    target: &CopyTarget<'_>,
    request: CopyRequest,
) -> (MadeCopy, Option<Lease>) {
    let CopyRequest {
        uuid,
        generation,
        with,
        ..
    } = request;
    let ledger = store.ledger::<ResidencyLedger<R>>();
    let sources = store.store::<R::Source>();
    let source = {
        let held = sources.read_recovered();
        (held.generation(&uuid) == Some(generation))
            .then(|| held.get(&uuid).cloned())
            .flatten()
    };
    let outcome = match (source, R::copy_target(target)) {
        (Some(source), Some(mut target)) => {
            // A make that panics fails this copy alone.
            let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                R::make(&source, &mut target)
            }));
            match made {
                Ok(Ok(copy)) => Outcome::Made(copy),
                Ok(Err(refusal)) => Outcome::Refused(refusal),
                Err(panic) => {
                    let why = panic
                        .downcast_ref::<&str>()
                        .map(|why| (*why).to_owned())
                        .or_else(|| panic.downcast_ref::<String>().cloned())
                        .unwrap_or_else(|| "no message".to_owned());
                    Outcome::Refused(ResidencyError::refused(
                        R::NAME,
                        format!("making the copy panicked: {why}"),
                    ))
                }
            }
        }
        _ => Outcome::NotMade,
    };
    // Only a copy made can go stale: it holds while its source is the one it was made from.
    let lease = matches!(outcome, Outcome::Made(_)).then(|| {
        Lease::new(move || sources.read_recovered().generation(&uuid) == Some(generation))
    });
    (
        MadeCopy::of::<R>(ledger, uuid, generation, with, outcome),
        lease,
    )
}
