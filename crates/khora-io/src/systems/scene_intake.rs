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

//! The scene loads prepared off the frame, committed at its boundary in the
//! order they were filed, and the returns to a checkpoint among them.

use std::sync::Arc;

use khora_core::lane::{OutputDeck, Reserve, Staged};
use khora_core::Runtime;
use khora_data::ecs::{DataSystemRegistration, SystemContext, TickPhase, World};
use khora_data::scene::loading::{LoadTicket, PreparedLoad};
use khora_data::scene::record::LoadReport;
use khora_data::scene::{Identity, LoadFailure};

use crate::checkpoints::CheckpointHub;
use crate::scene_loads::{LoadOutcome, SceneLoadHub};
use crate::serialization::{SerializationService, SerializationServiceError};

/// Commits into `world` every prepared load the reserve holds, files each outcome, and does
/// the returns to a checkpoint their turn reached.
///
/// Publishes `world`'s catalogue to the runtime's `SceneLoadHub` first, when
/// it moved. Nothing without a hub.
pub(crate) fn take_in_loads(world: &mut World, runtime: &Runtime) {
    let Some(hub) = runtime.resources.get::<Arc<SceneLoadHub>>() else {
        return;
    };
    hub.publish(world);
    let checkpoints = runtime.resources.get::<Arc<CheckpointHub>>();
    let reserve = runtime.look_up::<Reserve>();
    let mut prepared = reserve.map_or_else(Vec::new, |reserve| reserve.take::<PreparedLoad>());
    loop {
        // A return waits for the loads filed before it, and holds back those
        // filed after it.
        let until = checkpoints.and_then(|checkpoints| checkpoints.next_return());
        land_in_turn(std::mem::take(&mut prepared), until, world, runtime, hub);
        let (Some(checkpoints), Some(until)) = (checkpoints, until) else {
            return;
        };
        if hub.is_waiting_before(until) {
            return;
        }
        checkpoints.go_back_now(world, Some(runtime));
        hub.publish(world);
    }
}

/// Commits `prepared` and the loads waiting whose turn came, up to the one of ticket `until`.
fn land_in_turn(
    prepared: Vec<PreparedLoad>,
    until: Option<LoadTicket>,
    world: &mut World,
    runtime: &Runtime,
    hub: &SceneLoadHub,
) {
    let checkpoints = runtime.resources.get::<Arc<CheckpointHub>>();
    // In the order the loads were filed, whatever order they were prepared
    // in: one prepared again holds back those filed after it.
    let mut turn = hub.in_turn(prepared, until).into_iter();
    while let Some(load) = turn.next() {
        let request = load.refile.as_ref().map(|refile| refile.request.clone());
        match land(load, world, hub) {
            Some((ticket, outcome)) => {
                if let (Some(checkpoints), Some(request), Ok(_)) = (checkpoints, request, &outcome)
                {
                    checkpoints.note_landed(request);
                }
                hub.land(ticket, outcome);
            }
            None => {
                hub.wait_again(turn);
                break;
            }
        }
        // A load that registered what its file declares moved the
        // catalogue: the loads after it are checked against the new one.
        hub.publish(world);
    }
}

/// Commits `load` into `world`, and returns the ticket and the outcome to file.
///
/// `None` when it was filed again: prepared against components the world
/// changed since, or stamps the world's imprints have left.
fn land(
    load: PreparedLoad,
    world: &mut World,
    hub: &SceneLoadHub,
) -> Option<(LoadTicket, LoadOutcome)> {
    let ticket = load.ticket;
    let (prepared, left_out) = match load.outcome {
        Ok(prepared) => prepared,
        Err(message) => {
            let failure = LoadFailure {
                message,
                report: LoadReport::default(),
            };
            return Some((ticket, Err(SerializationServiceError::LoadFailed(failure))));
        }
    };
    let is_current = prepared.is_current(world) && !hub.is_outdated(ticket);
    if prepared.is_for(world) && !is_current {
        // Prepared again off the frame rather than on it, and never after a
        // replace emptied the world.
        PreparedLoad {
            ticket,
            replaces: load.replaces,
            outcome: Ok((prepared, left_out)),
            refile: load.refile,
        }
        .abandon();
        return None;
    }
    let mut report = if load.replaces && prepared.is_for(world) {
        let revisions = hub.revisions();
        SerializationService::replace_with(prepared, world, |stamps| revisions.restore(stamps))
    } else {
        // A load prepared for another world adds nothing and says so.
        prepared.commit(world, Identity::Keep).report
    };
    report.entries.extend(left_out);
    Some((ticket, Ok(report)))
}

fn scene_intake_system(
    world: &mut World,
    runtime: &Runtime,
    _deck: &mut OutputDeck,
    _ctx: SystemContext,
) {
    take_in_loads(world, runtime);
}

// At the frame boundary, whatever families are on: an editor editing a
// scene opens one, and restores the scene a play changed.
inventory::submit! {
    DataSystemRegistration {
        name: "scene_intake",
        phase: TickPhase::Boundary,
        run: scene_intake_system,
        order_hint: 0,
        runs_after: &[],
        observes: &[],
        role: khora_data::ecs::Role::Upkeep,
    }
}
