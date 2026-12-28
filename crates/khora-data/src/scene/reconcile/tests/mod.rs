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

//! Running worlds brought from one record to another, against what a load of the result gives.

mod live_edits;
mod loads;
mod refusals;
mod script_components;

use std::collections::{HashMap, HashSet};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use super::Reconciliation;
use crate::ecs::World;
use crate::scene::capture_world;
use crate::scene::record::{LoadReport, ReportEntry, ReportKind};
use crate::scene::sheet::tests::{assert_same_world, children, listed, opened};
use crate::scene::{LoadFailure, SceneRecord};

/// Tries to bring `world`, laid from `from`, to `to`.
fn try_bring(
    world: &mut World,
    from: &SceneRecord,
    to: &SceneRecord,
) -> Result<LoadReport, LoadFailure> {
    Reconciliation::between(from, to, &world.load_catalog())?.commit(world)
}

/// Brings `world`, laid from `from`, to `to`, and returns the report.
#[track_caller]
fn bring(world: &mut World, from: &SceneRecord, to: &SceneRecord) -> LoadReport {
    try_bring(world, from, to).unwrap_or_else(|e| panic!("the world is not brought: {e}"))
}

fn captured(world: &World) -> SceneRecord {
    capture_world(world).expect("the world captures")
}

/// `record` with its roots in the order of their ids.
///
/// Roots stand in the order of their entities' slots, which a world that keeps
/// its `EntityId`s cannot change: only the order under a parent is compared.
fn with_roots_sorted(record: &SceneRecord) -> SceneRecord {
    let mut children = children(record);
    if let Some(roots) = children.get_mut(&None) {
        roots.sort();
    }
    SceneRecord {
        entities: listed(&children),
        ..record.clone()
    }
}

/// Asserts `world` holds what a load of `expected` gives, siblings in the same order.
#[track_caller]
fn assert_is_a_load_of(world: &World, expected: &SceneRecord) {
    let loaded = opened(expected);
    assert_same_world(
        &with_roots_sorted(&captured(world)),
        &with_roots_sorted(&captured(&loaded)),
    );
}

/// Each live entity of `world`, by its identity.
fn entities(world: &World) -> HashMap<PersistentId, EntityId> {
    world
        .iter_entities()
        .map(|entity| (world.persistent_id(entity).expect("it has an id"), entity))
        .collect()
}

/// Asserts every identity both maps hold names the same entity in both.
#[track_caller]
fn assert_survivors_keep_their_entity(
    before: &HashMap<PersistentId, EntityId>,
    after: &HashMap<PersistentId, EntityId>,
) {
    for (id, entity) in before {
        if let Some(now) = after.get(id) {
            assert_eq!(now, entity, "{id:?} became another entity");
        }
    }
}

/// What the entries of `report` say two sides disagreed on, in no order.
fn disagreements<'r>(report: impl IntoIterator<Item = &'r ReportEntry>) -> HashSet<ReportEntry> {
    report
        .into_iter()
        .filter(|entry| {
            matches!(
                entry.kind,
                ReportKind::BothChanged | ReportKind::RemovedFromScene | ReportKind::MergeRefused
            )
        })
        .cloned()
        .collect()
}
