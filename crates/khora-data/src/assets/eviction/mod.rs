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
//! ([`Wanted`](crate::residency::Wanted)) and freed through its residency's
//! `release`; a stored value is kept while it is named or a device copy made
//! from it is held, and freed out of the store (a `Gone` arrival).

mod dormancy;
mod dormant;
mod holder;
mod liveness_config;

use khora_core::sync::RwLockExt;
use khora_core::time::SharedTime;
use khora_core::Runtime;

use khora_core::asset::AssetUUID;

use crate::assets::{AssetStore, AssetValueRegistration, NamedSet};
use crate::ecs::World;
use crate::residency::ResidencyRegistration;

pub use dormancy::Dormancy;
pub use dormant::Dormant;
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
    /// goes after its last device copy.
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
        let named = NamedSet::scan(world, runtime, store);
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
        for (holder, uuid) in self.dormancy.choose(&config, self.runs, seconds) {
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
                        freed_values += 1;
                    }
                }
            }
            self.dormancy.observe_gone(holder, uuid);
        }
        if self.last_evicted_count > retired || freed_values > 0 {
            log::trace!(
                "AssetEviction: freed {} device copies and {freed_values} stored values nothing wants",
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

#[cfg(test)]
mod tests;
