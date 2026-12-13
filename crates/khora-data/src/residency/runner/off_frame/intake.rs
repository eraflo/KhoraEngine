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

//! The device copies made off the frame, landed at its boundary into the asset store.

use khora_core::lane::{OutputDeck, Reserve};
use khora_core::Runtime;

use crate::assets::AssetStore;
use crate::ecs::{DataSystemRegistration, Role, SystemContext, TickPhase, World};
use crate::residency::runner::MadeCopy;

/// Lands every copy made off the frame that the runtime's reserve holds.
///
/// A copy lands while its source, and each dependency's copy, is still the
/// one it was made from; a stale copy is retired, released at the next
/// maintenance, and its source asked for again. A refused make is tried again
/// on the residency's next run. Nothing without a reserve or an asset store.
pub fn take_in_copies(runtime: &Runtime) {
    let Some(reserve) = runtime.look_up::<Reserve>() else {
        return;
    };
    let made = reserve.take::<MadeCopy>();
    if made.is_empty() {
        return;
    }
    let Some(store) = runtime.resources.get::<AssetStore>() else {
        log::warn!(
            "{} device copies landed, but the engine holds no asset store",
            made.len()
        );
        return;
    };
    for copy in made {
        copy.land(store);
    }
    // A copy chained on another lands after it, in the same boundary.
    store.ledger::<super::LandedTickets>().clear();
}

fn residency_intake_system(
    _world: &mut World,
    runtime: &Runtime,
    _deck: &mut OutputDeck,
    _ctx: SystemContext,
) {
    take_in_copies(runtime);
}

// At the frame boundary, whatever families are on, before the residencies run.
inventory::submit! {
    DataSystemRegistration {
        name: "residency_intake",
        phase: TickPhase::Boundary,
        run: residency_intake_system,
        order_hint: 0,
        runs_after: &[],
        observes: &[],
        role: Role::Upkeep,
    }
}
