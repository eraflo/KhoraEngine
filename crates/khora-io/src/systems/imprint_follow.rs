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

//! The live imprints brought to their stamps' files, at a frame's boundary.
//!
//! A stamp whose file changed is stale (`asset_reload` hears of it); this
//! system files the follow, which the `loading` family prepares off the frame,
//! and commits it once prepared. See the book: concepts/stamps.md.

use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_core::event::Channel;
use khora_core::lane::{OutputDeck, Reserve};
use khora_core::problems::{Problem, ProblemSeverity, ProblemSource, Problems};
use khora_core::sync::LockExt;
use khora_core::Runtime;
use khora_data::ecs::{DataSystemRegistration, Imprint, SystemContext, TickPhase, World};
use khora_data::scene::record::ReportKind;
use khora_data::scene::{
    FollowOutcome, FollowRequest, PreparedFollow, StampLibrary, StampRevisions,
};

use crate::asset::AssetService;

/// Commits the follow prepared, then files the next one the stale stamps ask for.
///
/// Nothing without the stamps' revisions, a library to read their files from, or a reserve.
fn follow_stamps(world: &mut World, runtime: &Runtime) {
    let (Some(revisions), Some(library), Some(requests), Some(reserve)) = (
        runtime.resources.get::<Arc<StampRevisions>>(),
        runtime.resources.get::<StampLibrary>(),
        runtime.resources.get::<Channel<FollowRequest>>(),
        runtime.look_up::<Reserve>(),
    ) else {
        return;
    };
    let mut adapted = None;
    for follow in reserve.take::<PreparedFollow>() {
        let outcome = follow.commit(world);
        for (stamp, reason) in &outcome.refused {
            log::warn!("the imprints of the stamp {stamp} stay as they are: {reason}");
        }
        if !outcome.followed.is_empty() || !outcome.refused.is_empty() {
            adapted = Some(outcome);
        }
    }
    if let Some(request) = revisions.file_follow(world, Arc::clone(&library.0)) {
        requests.send(request);
    }
    report(world, runtime, revisions, adapted);
}

/// Reports to `Problems` why stamps are not followed, and what following the others `adapted`.
///
/// `None` keeps what the last follow adapted, on the entities still there.
fn report(
    world: &World,
    runtime: &Runtime,
    revisions: &StampRevisions,
    adapted: Option<FollowOutcome>,
) {
    let Some(problems) = runtime.resources.get::<Arc<Problems>>() else {
        return;
    };
    let told = problems.of_source(&ProblemSource::Imprints);
    if told.is_empty() && adapted.is_none() {
        return;
    }
    let refusals = revisions.refusals().into_iter();
    let mut found: Vec<Problem> = refusals
        .map(|(stamp, reason)| {
            let name = name_of(runtime, stamp);
            Problem {
                note: Some("They follow it once its file reads again.".to_owned()),
                module: name.clone(),
                ..Problem::new(
                    ProblemSeverity::Error,
                    format!(
                        "the imprints of {} stay as they are: {reason}",
                        name.unwrap_or_else(|| format!("the stamp {stamp}"))
                    ),
                )
            }
        })
        .collect();
    match &adapted {
        Some(outcome) => found.extend(warnings(world, runtime, outcome)),
        None => found.extend(told.iter().filter_map(|problem| {
            let stands = problem.severity == ProblemSeverity::Warning
                && problem.entity.is_some_and(|entity| world.contains(entity));
            stands.then(|| problem.clone())
        })),
    }
    if found != told {
        problems.report(ProblemSource::Imprints, found);
    }
}

/// Returns what a follow adapted, each on the entity it is about, else on its imprint's root.
fn warnings(world: &World, runtime: &Runtime, outcome: &FollowOutcome) -> Vec<Problem> {
    let entries = outcome.report.entries.iter().zip(&outcome.about);
    entries
        // A value the imprint overrides and its stamp changed too stays the
        // imprint's: what overriding means, not a problem.
        .filter(|(entry, _)| entry.kind != ReportKind::BothChanged)
        .map(|(entry, root)| {
            let stamp = world.get::<Imprint>(*root).map(|imprint| imprint.stamp);
            let name = stamp.and_then(|stamp| name_of(runtime, stamp));
            let message = match (&entry.kind, &entry.component) {
                (ReportKind::RemovedFromScene, Some(component)) => format!(
                    "the stamp took away a `{component}` this imprint had changed: \
                     its changes were dropped"
                ),
                (ReportKind::RemovedFromScene, None) => "the stamp took away an entity this \
                     imprint had changed: its changes were dropped"
                    .to_owned(),
                _ => entry.to_string(),
            };
            let entity = entry.entity.and_then(|id| world.entity_with_id(id));
            Problem {
                entity: Some(entity.unwrap_or(*root)),
                component: entry.component.clone(),
                field: (!entry.path.is_empty()).then(|| entry.path.clone()),
                note: name.map(|name| format!("Its stamp, {name}, was edited.")),
                ..Problem::new(ProblemSeverity::Warning, message)
            }
        })
        .collect()
}

/// Returns the file of the stamp `stamp`, as the project's index lists it, or last did.
fn name_of(runtime: &Runtime, stamp: AssetUUID) -> Option<String> {
    let service = runtime.services.get::<Arc<Mutex<AssetService>>>()?;
    service.lock_recovered().file_of(&stamp)
}

fn imprint_follow_system(
    world: &mut World,
    runtime: &Runtime,
    _deck: &mut OutputDeck,
    _ctx: SystemContext,
) {
    follow_stamps(world, runtime);
}

// At the frame boundary, whatever families are on: an editor saves a stamp
// while the scene it is used in is edited.
inventory::submit! {
    DataSystemRegistration {
        name: "imprint_follow",
        phase: TickPhase::Boundary,
        run: imprint_follow_system,
        order_hint: 0,
        // A scene landing now is followed with the rest.
        runs_after: &["scene_intake"],
        observes: &[],
        role: khora_data::ecs::Role::Upkeep,
    }
}
