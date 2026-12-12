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

//! [`AssetEviction`]: releases the device copies nothing wants any more.
//!
//! It releases under a per-frame budget. A residency's copy is kept while its
//! source is wanted ([`Wanted`](crate::residency::Wanted)); every copy is freed
//! through its residency's `release`.

use khora_core::Runtime;

use crate::assets::{AssetStore, NamedSet};
use crate::ecs::World;
use crate::residency::ResidencyRegistration;

/// Default number of copies nothing wants released per frame, every residency together.
///
/// Bounded so a burst of despawns spreads its teardown over several frames.
const DEFAULT_MAX_PER_FRAME: usize = 16;

/// The GPU asset caches' maintenance service, the twin of
/// [`EcsMaintenance`](crate::ecs::EcsMaintenance).
///
/// Ticked in [`TickPhase::Maintenance`](crate::ecs::TickPhase::Maintenance),
/// after the frame's render has read the caches; it removes only what no
/// reference names, so it never changes game semantics.
pub struct AssetEviction {
    max_per_frame: usize,
    last_evicted_count: usize,
}

impl AssetEviction {
    /// Creates a new eviction service with the default per-frame budget.
    pub fn new() -> Self {
        Self {
            max_per_frame: DEFAULT_MAX_PER_FRAME,
            last_evicted_count: 0,
        }
    }

    /// Creates a new eviction service with a custom per-frame budget.
    pub fn with_budget(max_per_frame: usize) -> Self {
        Self {
            max_per_frame,
            last_evicted_count: 0,
        }
    }

    /// Frees every retired copy, then up to `max_per_frame` copies nothing wants.
    ///
    /// The retired copies are those the residencies took out of the store
    /// because their source was replaced or went; they are outside the
    /// budget, being already out of the store. Copies nothing wants are freed
    /// dependents first: a material before the textures it binds.
    pub fn tick(&mut self, world: &World, runtime: &Runtime) {
        self.last_evicted_count = 0;
        let Some(store) = runtime.resources.get::<AssetStore>() else {
            return;
        };
        // Dependents first: a superseded copy goes in the maintenance its last
        // dependent made with it is released in.
        let residencies = ResidencyRegistration::in_order();
        for residency in residencies.iter().rev() {
            self.last_evicted_count += residency.copies.free_retired(runtime);
        }
        let mut remaining = self.max_per_frame;
        if remaining == 0 {
            return;
        }
        let retired = self.last_evicted_count;
        {
            let named = NamedSet::scan(world, runtime, store);
            for residency in residencies.iter().rev() {
                if remaining == 0 {
                    break;
                }
                let evicted = residency.copies.evict(runtime, &named, remaining);
                remaining -= evicted;
                self.last_evicted_count += evicted;
            }
        }
        if self.last_evicted_count > retired {
            log::trace!(
                "AssetEviction: reclaimed {} device copies nothing wants",
                self.last_evicted_count - retired
            );
        }
    }

    /// Returns the number of GPU assets freed by the last [`tick`](Self::tick).
    pub fn last_evicted_count(&self) -> usize {
        self.last_evicted_count
    }

    /// Returns the maximum number of orphans freed per frame.
    pub fn max_per_frame(&self) -> usize {
        self.max_per_frame
    }
}

impl Default for AssetEviction {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
