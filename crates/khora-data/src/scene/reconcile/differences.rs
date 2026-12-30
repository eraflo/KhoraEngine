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

//! What two records of a scene differ on, and what of a world compares with it.

use std::collections::{HashMap, HashSet};

use khora_core::ecs::PersistentId;

use super::super::apply::LoadFailure;
use super::super::declared::DeclaredRecord;
use super::super::record::{same, ReportEntry};
use super::super::scene_record::SceneRecord;
use super::super::sheet::PARENT;
use super::live::{touched_rows, whole_rows};
use super::naming::Naming;
use super::rows::{find, Rows};
use crate::ecs::World;

/// Two records of a scene, and the part of each where they differ.
#[derive(Debug, Clone)]
pub(super) struct Differences {
    /// What they differ on, as the first one has it.
    pub(super) from: Rows,
    /// The same, as the second one has it.
    pub(super) to: Rows,
    /// The components they differ on, of each entity in either part.
    touched: Vec<(PersistentId, Vec<String>)>,
    /// Whether an entity, a parent or an order differs: every entity is then in both parts.
    moves: bool,
    /// Both, whole: an entity lost is compared on all it holds.
    records: Box<(SceneRecord, SceneRecord)>,
    /// How both declare their run-time components.
    declared: Vec<DeclaredRecord>,
}

impl Differences {
    /// Returns what `from` and `to` differ on, both as this build reads them.
    pub(super) fn between(from: SceneRecord, to: SceneRecord) -> Self {
        let (all_from, all_to) = (Rows::of(&from), Rows::of(&to));
        let names = differing(&all_from, &all_to);
        let moves =
            from.entities != to.entities || names.values().any(|names| names.contains(PARENT));
        let part = |rows: &Rows| {
            let kept = rows.0.iter().filter_map(|(id, components)| {
                let names = names.get(id);
                let differs = |name: &str| {
                    (moves && name == PARENT) || names.is_some_and(|names| names.contains(name))
                };
                let components = components.iter().filter(|(name, _)| differs(name));
                (moves || names.is_some()).then(|| (*id, components.cloned().collect()))
            });
            Rows(kept.collect())
        };
        let (from_part, to_part) = (part(&all_from), part(&all_to));

        let mut listed = HashSet::new();
        let touched = from_part
            .0
            .iter()
            .chain(&to_part.0)
            .filter(|(id, _)| listed.insert(*id))
            .map(|(id, _)| {
                let names = names.get(id).into_iter().flatten();
                let mut names: Vec<String> = names.map(|name| (*name).to_owned()).collect();
                names.sort();
                (*id, names)
            })
            .collect();
        let mut declared = to.declared.clone();
        for known in &from.declared {
            if !declared.iter().any(|declared| declared.name == known.name) {
                declared.push(known.clone());
            }
        }
        Self {
            from: from_part,
            to: to_part,
            touched,
            moves,
            records: Box::new((from, to)),
            declared,
        }
    }

    /// Returns the second record, whole.
    pub(super) fn second(&self) -> &SceneRecord {
        &self.records.1
    }

    /// Returns whether `entry` is about a component the two records differ on.
    pub(super) fn concern(&self, entry: &ReportEntry) -> bool {
        let Some((entity, component)) = entry.entity.zip(entry.component.as_deref()) else {
            return false;
        };
        let mut touched = self.touched.iter();
        let names = touched.find(|(id, _)| *id == entity);
        names.is_some_and(|(_, names)| names.iter().any(|name| name == component))
    }

    /// Returns both parts as records, the entities in `whole` with all they hold.
    pub(super) fn sides(&self, whole: &HashSet<PersistentId>) -> (SceneRecord, SceneRecord) {
        let (from, to) = (&self.records.0, &self.records.1);
        (
            self.as_record(self.from.with_whole(whole, from)),
            self.as_record(self.to.with_whole(whole, to)),
        )
    }

    /// Returns `rows` as a record declaring its components as the two do.
    pub(super) fn as_record(&self, rows: Rows) -> SceneRecord {
        rows.into_record(&self.declared)
    }

    /// Reads what `world` holds of what the two records differ on, and all the entities
    /// in `whole` hold.
    ///
    /// One asleep is there as the first record has it, but for where it hangs: a zone never
    /// leaves with half a branch.
    ///
    /// # Errors
    /// A value cannot be written down.
    pub(super) fn now(
        &self,
        world: &World,
        naming: &Naming<'_>,
        whole: &HashSet<PersistentId>,
    ) -> Result<Rows, LoadFailure> {
        let mut rows = match self.moves {
            true => whole_rows(world, naming, &self.touched, whole)?,
            false => touched_rows(world, naming, &self.touched)?,
        };
        if world.asleep_count() == 0 {
            return Ok(rows);
        }
        let ids = self.touched.iter().map(|(id, _)| *id);
        let asleep: HashSet<PersistentId> = ids.filter(|id| naming.is_asleep(*id, world)).collect();
        let from = self.from.with_whole(whole, &self.records.0);
        let from = from.without_parents(&asleep);
        let mut held = from.by_entity();
        for id in asleep {
            rows.0
                .push((id, held.remove(&id).unwrap_or_default().to_vec()));
        }
        Ok(rows)
    }
}

/// Returns the names of the components each entity of either part holds otherwise in the other.
fn differing<'r>(from: &'r Rows, to: &'r Rows) -> HashMap<PersistentId, HashSet<&'r str>> {
    let (before, after) = (from.by_entity(), to.by_entity());
    let mut differing: HashMap<PersistentId, HashSet<&str>> = HashMap::new();
    for (rows, other) in [(from, &after), (to, &before)] {
        for (id, components) in &rows.0 {
            let others = other.get(id).copied().unwrap_or_default();
            let names = components
                .iter()
                .filter(|(name, value)| !find(others, name).is_some_and(|known| same(known, value)))
                .map(|(name, _)| name.as_str());
            for name in names {
                differing.entry(*id).or_default().insert(name);
            }
        }
    }
    differing
}
