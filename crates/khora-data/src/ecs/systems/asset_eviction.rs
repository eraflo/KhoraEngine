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

//! Device copy eviction: frees the copies the residencies retired, and those nothing wants any more.
//!
//! The residencies make a device copy of what lands in the store, so without
//! this pass a despawn or an inline material edit would leak device memory.

use std::sync::{Arc, Mutex};

use khora_core::lane::OutputDeck;
use khora_core::Runtime;

use crate::assets::AssetEviction;
use crate::ecs::{DataSystemRegistration, SystemContext, TickPhase, World};

fn asset_eviction_system(
    world: &mut World,
    runtime: &Runtime,
    _deck: &mut OutputDeck,
    _ctx: SystemContext,
) {
    let Some(eviction) = runtime.resources.get::<Arc<Mutex<AssetEviction>>>() else {
        return;
    };
    if let Ok(mut guard) = eviction.lock() {
        guard.tick(world, runtime);
    }
}

inventory::submit! {
    DataSystemRegistration {
        name: "asset_eviction",
        phase: TickPhase::Maintenance,
        run: asset_eviction_system,
        // After `ecs_maintenance` (order_hint 0) so orphan rows are compacted
        // first; either order is correct since the query skips orphan rows.
        order_hint: 1,
        runs_after: &["ecs_maintenance"],
        observes: &[],
        role: crate::ecs::Role::Upkeep,
    }
}
