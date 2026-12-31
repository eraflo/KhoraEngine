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

//! [`AssetEviction`]: frees the copies nothing wants any more, on the device and in the store.
//!
//! A copy nothing wants falls asleep ([`Dormancy`]) and is freed once it has
//! slept as long as the [`LivenessConfig`] says, oldest first, a bounded
//! number a run. A residency's copy is kept while its source is wanted
//! ([`Wanted`]) and freed through its residency's
//! `release`; a stored value is kept while it is named or a device copy made
//! from it is held, and freed out of the store (a `Gone` arrival).

mod asleep_since;
mod dormancy;
mod holder;
mod liveness_config;

use khora_core::sync::RwLockExt;
use khora_core::time::SharedTime;
use khora_core::Runtime;

use khora_core::asset::AssetUUID;

use crate::assets::{
    AssetPins, AssetStore, AssetValueRegistration, CpuReaderRegistration, NamedSet, Rereadable,
    Restores, SharedNamedIndex,
};
use crate::ecs::World;
use crate::residency::{ResidencyRegistration, Wanted};

pub use asleep_since::AsleepSince;
pub use dormancy::Dormancy;
pub use holder::Holder;
pub use liveness_config::LivenessConfig;

/// The asset copies' maintenance service, the twin of
/// [`EcsMaintenance`](crate::ecs::EcsMaintenance).
///
/// Ticked in [`TickPhase::Maintenance`](crate::ecs::TickPhase::Maintenance),
/// after the frame's render has read the copies; it removes only what no
/// reference names, so it never changes game semantics.
#[derive(Default)]
pub struct AssetEviction {
    /// The copies nothing wants, asleep until they are freed.
    dormancy: Dormancy,
    /// The maintenance runs ticked so far.
    runs: u64,
    last_evicted_count: usize,
}

impl AssetEviction {
    /// Creates a new eviction service, with no copy asleep.
    pub fn new() -> Self {
        Self::default()
    }

    /// Frees every retired copy, then the copies nothing wants that have slept long enough.
    ///
    /// The retired copies are those the residencies took out of the store
    /// because their source was replaced or went: already out of the store,
    /// they are freed whatever the bound. A copy nothing wants falls asleep;
    /// it is freed once dormant `min_dormant_runs` runs and
    /// `max_dormant_seconds` of real time, oldest first, at most
    /// `frees_per_run` a run (the runtime's [`LivenessConfig`], else the
    /// default). A copy is wanted while a copy depending on it is held, so a
    /// dependent always goes before what it depends on; a stored value is
    /// wanted while it is named or a device copy made from it is held, so it
    /// goes after its last device copy. Last, what the run has left of
    /// `frees_per_run` sheds the bytes of named values no CPU reader needs.
    pub fn tick(&mut self, world: &World, runtime: &Runtime) {
        self.last_evicted_count = 0;
        self.runs += 1;
        let Some(store) = runtime.resources.get::<AssetStore>() else {
            return;
        };
        // Dependents first: a superseded copy goes in the maintenance its last
        // dependent made with it is released in.
        let residencies = ResidencyRegistration::in_order();
        for residency in residencies.iter().rev() {
            self.last_evicted_count += residency.copies.free_retired(runtime);
        }
        let retired = self.last_evicted_count;

        let config = runtime
            .resources
            .get::<LivenessConfig>()
            .copied()
            .unwrap_or_default();
        let seconds = runtime
            .resources
            .get::<SharedTime>()
            .map_or(0.0, |time| time.read_recovered().real_seconds());
        let named = store
            .ledger::<SharedNamedIndex>()
            .named(world, runtime, store);
        for residency in &residencies {
            let unwanted = residency.copies.unwanted(runtime, &named);
            self.dormancy.observe(
                Holder::Copies(residency.name),
                &unwanted,
                self.runs,
                seconds,
            );
        }
        // A stored value is wanted while it is named or a device copy made
        // from it is held: it falls asleep once its last copy is freed.
        for binding in inventory::iter::<AssetValueRegistration> {
            let made_from = |uuid: AssetUUID| {
                residencies.iter().any(|residency| {
                    residency.source_kind == binding.kind
                        && residency.copies.holds_made_from(store, uuid)
                })
            };
            let unwanted: Vec<AssetUUID> = (binding.stored)(store)
                .into_iter()
                .filter(|uuid| !named.names(*uuid, binding.kind) && !made_from(*uuid))
                .collect();
            self.dormancy
                .observe(Holder::Store(binding.kind), &unwanted, self.runs, seconds);
        }

        let mut freed_values = 0;
        let chosen = self.dormancy.choose(&config, self.runs, seconds);
        let sheds = config.frees_per_run.saturating_sub(chosen.len());
        for (holder, uuid) in chosen {
            match holder {
                Holder::Copies(name) => {
                    let Some(residency) =
                        residencies.iter().find(|residency| residency.name == name)
                    else {
                        continue;
                    };
                    if residency.copies.evict_copy(runtime, uuid) {
                        self.last_evicted_count += 1;
                    }
                }
                Holder::Store(kind) => {
                    if let Some(binding) = AssetValueRegistration::of_kind(kind) {
                        (binding.remove)(store, uuid);
                        store.ledger::<Rereadable>().forget(uuid);
                        freed_values += 1;
                    }
                }
            }
            self.dormancy.observe_gone(holder, uuid);
        }
        let shed = shed_uploaded(store, &named, &residencies, sheds);
        if self.last_evicted_count > retired || freed_values > 0 || shed > 0 {
            log::trace!(
                "AssetEviction: freed {} device copies and {freed_values} stored values nothing wants, shed {shed}",
                self.last_evicted_count - retired
            );
        }
    }

    /// Returns the number of GPU assets freed by the last [`tick`](Self::tick).
    pub fn last_evicted_count(&self) -> usize {
        self.last_evicted_count
    }

    /// Returns the copies nothing wants, asleep until they are freed.
    pub fn dormancy(&self) -> &Dormancy {
        &self.dormancy
    }
}

/// Sheds the bytes of at most `bound` stored values no CPU reader needs; returns how many.
///
/// A shed value a CPU reader wants again is asked back.
///
/// A value is shed when it is named (one nothing names sleeps instead), not
/// as a value made in code, read from a file or a local source at its
/// present generation ([`Rereadable`]: so it can be put back as it was), no
/// [`CpuReaderRegistration`] of its kind wants it, and a residency of its
/// kind made a copy of it with every copy asked of it made and current. Its
/// generation and what it names are kept; a residency needing it again asks
/// it back ([`Restores`]).
fn shed_uploaded(
    store: &AssetStore,
    named: &NamedSet,
    residencies: &[&'static ResidencyRegistration],
    bound: usize,
) -> usize {
    let mut shed = 0;
    for binding in inventory::iter::<AssetValueRegistration> {
        let kind = binding.kind;
        let makers: Vec<_> = residencies
            .iter()
            .filter(|residency| residency.source_kind == kind)
            .collect();
        if makers.is_empty() {
            continue;
        }
        let wants = |wanted: Wanted, uuid: AssetUUID| match wanted {
            Wanted::Named => named.names(uuid, kind),
            Wanted::NamedBy(holders) => named.named_by(holders, uuid, kind),
            Wanted::Dependency => false,
        };
        let read = |uuid: AssetUUID| {
            CpuReaderRegistration::readers_of(kind).any(|reader| wants(reader.wanted, uuid))
        };
        let rereadable = store.ledger::<Rereadable>();
        let pins = store.ledger::<AssetPins>();
        let mut values = (binding.stored)(store);
        values.sort_unstable();
        for uuid in values {
            // A shed value a CPU reader wants again is asked back.
            if (binding.is_shed)(store, uuid) {
                if read(uuid) {
                    store.ledger::<Restores>().request(uuid, kind);
                }
                continue;
            }
            if shed == bound {
                continue;
            }
            let eligible = named.names(uuid, kind)
                && !named.names_made(uuid, kind)
                && !(binding.is_shed)(store, uuid)
                && (binding.generation)(store, uuid)
                    .is_some_and(|generation| rereadable.can_read_again(uuid, generation))
                && !pins.pins_local_without_source(uuid, kind)
                && !read(uuid)
                // Every residency wanting a copy of it holds one, settled.
                && makers.iter().all(|maker| {
                    let wanted =
                        wants(maker.wanted, uuid) || maker.wanted_as_dependency(store, uuid);
                    let made = maker.copies.holds_made_from(store, uuid);
                    (!wanted || made) && maker.copies.settled(store, uuid)
                })
                && makers
                    .iter()
                    .any(|maker| maker.copies.holds_made_from(store, uuid));
            if eligible && (binding.shed)(store, uuid) {
                shed += 1;
            }
        }
    }
    shed
}

#[cfg(test)]
mod tests;
