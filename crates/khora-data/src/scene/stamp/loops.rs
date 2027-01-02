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

//! Loops an imprint's moves close through the scene around it, once its stamp changed.
//!
//! See the book: concepts/stamps.md, "Overrides".

use std::collections::{HashMap, HashSet};

use khora_core::ecs::PersistentId;

use super::super::load::pages::{component, components_of};
use super::super::record::ReportEntry;
use super::super::scene_record::SceneRecord;
use super::super::sheet::{named_by, refuse, undo_loops, Sheet, PARENT};
use crate::scene::load::pages::OwnedComponents;
use crate::scene::record::SharedRecord;

/// The `Parent` in its stamp of each member an imprint moved, `None` for a root there.
pub(super) type Hung = HashMap<PersistentId, Option<(String, SharedRecord)>>;

/// Returns what each member of `base` that `sheet` moved hangs from there, if anything.
pub(super) fn hung_in(base: &SceneRecord, sheet: &Sheet) -> Hung {
    let mut moved = sheet.hung().peekable();
    if moved.peek().is_none() {
        return HashMap::new();
    }
    let held = components_of(base);
    let listed: HashSet<PersistentId> = base.entities.iter().copied().collect();
    moved
        .filter(|id| listed.contains(id))
        .map(|id| {
            let parent = held.get(&id).and_then(|held| component(held, PARENT));
            (id, parent.map(|parent| (PARENT.to_owned(), parent.clone())))
        })
        .collect()
}

/// Gives back to its stamp each move of `hung` that closes a loop through the scene.
///
/// Each sheet was laid over its stamp alone: a member the stamp hangs elsewhere today
/// can meet one the author hung from an entity of the scene.
pub(super) fn undo_moves(
    entities: &[PersistentId],
    rows: &mut HashMap<PersistentId, OwnedComponents>,
    hung: &Hung,
    report: &mut Vec<ReportEntry>,
) {
    if hung.is_empty() {
        return;
    }
    let mut parents: HashMap<PersistentId, PersistentId> = entities
        .iter()
        .filter_map(|id| {
            let (_, parent) = rows.get(id)?.iter().find(|(name, _)| name == PARENT)?;
            Some((*id, named_by(parent)?))
        })
        .collect();
    let undone = undo_loops(
        entities,
        &mut parents,
        hung.keys().copied().collect(),
        |id| named_by(&hung.get(&id)?.as_ref()?.1),
    );
    for id in &undone {
        let components = rows.entry(*id).or_default();
        components.retain(|(name, _)| name != PARENT);
        components.extend(hung.get(id).cloned().flatten());
    }
    let undone: Vec<_> = undone.into_iter().map(|id| (id, PARENT)).collect();
    refuse(report, &undone);
}
