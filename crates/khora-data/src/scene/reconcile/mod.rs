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

//! Bringing a running world from one composed record to another, touching only what differs.
//!
//! See the book: concepts/stamps.md, "An edited stamp reaches its imprints".

mod bringing;
mod differences;
mod live;
mod naming;
mod readers;
mod rows;
mod steps;

use std::collections::{HashMap, HashSet};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ReservationHold};

use super::apply::{LoadFailure, StagedRow};
use super::declared::DeclaredRecord;
use super::load_catalog::LoadCatalog;
use super::record::{LoadReport, ReportEntry, ReportKind};
use super::save::scene_as_read;
use super::scene_record::SceneRecord;
use super::sheet::Sheet;
use crate::ecs::World;
pub(super) use bringing::{are_for_the_whole_scene, Bringing};
use differences::Differences;
use live::Resolving;
pub(super) use naming::{Naming, Slots};
use readers::Readers;
use rows::Rows;
use steps::Steps;

/// What brings a world laid from one record to another record, made without the world.
///
/// What the world changed since it was laid stays the world's, by the rules a
/// [`Sheet`] merges by.
#[derive(Debug, Clone)]
pub struct Reconciliation {
    differences: Differences,
    /// What brings a world that changed nothing there.
    steps: Steps,
    readers: Readers,
    /// What reading the second record adapted, where it differs from the first.
    report: Vec<ReportEntry>,
}

impl Reconciliation {
    /// Returns what brings a world laid from `from` to `to`, two records with their imprints expanded.
    ///
    /// Both are read as `catalog`'s world declares its components. Runs on any thread.
    ///
    /// # Errors
    /// A record cannot be read: a component neither known, declared nor retired.
    pub fn between(
        from: &SceneRecord,
        to: &SceneRecord,
        catalog: &LoadCatalog,
    ) -> Result<Self, LoadFailure> {
        let under: Vec<DeclaredRecord> = from
            .declared
            .iter()
            .chain(&to.declared)
            .filter_map(|declared| catalog.declaration_of(&declared.name))
            .collect();
        let (from, _) = scene_as_read(from, &under)?;
        let (to, report) = scene_as_read(to, &under)?;
        let differences = Differences::between(from, to);
        let steps = Steps::between(&differences.from, &differences.to);
        let used = steps.given.iter().map(|(_, name, _)| name.as_str());
        let mut report = report.entries;
        report.retain(|entry| differences.concern(entry));
        Ok(Self {
            readers: Readers::of(catalog, differences.second(), used)?,
            differences,
            steps,
            report,
        })
    }

    /// Adds to what it reports `said`, on the record's own entities.
    pub(super) fn say(&mut self, said: impl IntoIterator<Item = ReportEntry>) {
        self.report.extend(said);
    }

    /// Returns whether there is nothing to bring.
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// Brings `world` to the new record, atomically, and returns what the merge adapted.
    ///
    /// An entity in both records keeps its `EntityId`. Only what differs between
    /// the two records is read or written.
    ///
    /// # Errors
    /// The world's components changed since [`between`](Self::between), or a value
    /// cannot be read; `world` is then exactly as it was.
    pub fn commit(self, world: &mut World) -> Result<LoadReport, LoadFailure> {
        if !self.readers.stand_in(world) {
            return Err(refused(
                "the world's components changed since this was prepared".to_owned(),
            ));
        }
        world.ready_reservations(self.steps.gained.len());
        let hold = world.hold_reservations();
        let bringing = self.read(world, &hold, &Naming::same())?;
        self.register(world);
        Ok(bringing.write(world, &hold))
    }

    /// Returns how many entities it makes in a world that changed nothing.
    pub(super) fn gains(&self) -> usize {
        self.steps.gained.len()
    }

    /// Registers in `world` the declared components it brings and `world` lacks.
    pub(super) fn register(&self, world: &mut World) {
        self.readers.register(world);
    }

    /// Reads all it writes into `world`, whose entities `naming` names, reserving through `hold`.
    ///
    /// # Errors
    /// A value cannot be written down or read.
    pub(super) fn read(
        &self,
        world: &World,
        hold: &ReservationHold,
        naming: &Naming<'_>,
    ) -> Result<Bringing, LoadFailure> {
        let mut report = self.report.clone();
        // What the world changed on an entity it loses is said, whichever component.
        let differences = &self.differences;
        let mut whole: HashSet<PersistentId> = self.steps.lost.iter().copied().collect();
        let mut now = differences.now(world, naming, &whole)?;
        // A world that changed nothing there takes the new record as it is,
        // which is what laying an empty sheet over it gives.
        if now.is_same_as(&differences.from) {
            return self.stage(&self.steps, world, hold, naming, report);
        }
        // The world's own entities that hang from one that goes: they stay, as roots.
        let mut let_go: HashSet<PersistentId> = HashSet::new();
        loop {
            let (from, to) = differences.sides(&whole);
            let held = differences.as_record(now.without_parents(&let_go));
            let (composed, adapted) = Sheet::between(&from, &held).over(&to);
            let steps = Steps::between(&now, &Rows::of(&composed));
            let hanging = now.hanging_from(&steps.lost, |id| !naming.is_of_the_record(id));
            if !hanging.is_empty() {
                let_go.extend(hanging);
                continue;
            }
            // One that goes with an entity the world destroyed is lost too.
            let before = whole.len();
            whole.extend(&steps.lost);
            if whole.len() == before {
                report.extend(adapted);
                return self.stage(&steps, world, hold, naming, report);
            }
            now = differences.now(world, naming, &whole)?;
        }
    }

    /// Reads every value `steps` writes, its entities named by `naming`.
    fn stage(
        &self,
        steps: &Steps,
        world: &World,
        hold: &ReservationHold,
        naming: &Naming<'_>,
        mut report: Vec<ReportEntry>,
    ) -> Result<Bringing, LoadFailure> {
        // One away with its zone comes back as it was left.
        let but_for_those_asleep = (world.asleep_count() > 0)
            .then(|| steps.but_for(|id| naming.is_asleep(id, world)))
            .filter(|(_, left)| !left.is_empty());
        let steps = match &but_for_those_asleep {
            Some((steps, left)) => {
                report.extend(left.iter().map(|id| ReportEntry {
                    entity: Some(*id),
                    component: None,
                    path: String::new(),
                    kind: ReportKind::NotLoaded {
                        reason: "it, or what it would hang from, is of a zone left".to_owned(),
                    },
                }));
                steps
            }
            None => steps,
        };
        let made: HashMap<PersistentId, EntityId> = steps
            .gained
            .iter()
            .map(|id| (*id, hold.reserve()))
            .collect();
        let lost: HashSet<PersistentId> = steps.lost.iter().copied().collect();
        let nowhere = world.load_catalog().nowhere();
        let mut references = Resolving {
            world,
            naming,
            nowhere,
            made: &made,
            lost: &lost,
            current: None,
            report: Vec::new(),
        };
        let mut rows: HashMap<PersistentId, StagedRow> = HashMap::new();
        let mut bringing = Bringing::default();
        for (id, name, value) in &steps.given {
            references.current = Some((*id, name.clone()));
            let (key, staged) = self.readers.staged(name, value, &mut references)?;
            report.extend(staged.report.into_iter().map(|entry| ReportEntry {
                entity: Some(*id),
                component: Some(name.clone()),
                ..entry
            }));
            if made.contains_key(id) {
                rows.entry(*id).or_default().push((key, staged.component));
            } else if let Some(entity) = references.entity(*id) {
                bringing.given.push((entity, staged.component));
            }
        }
        report.append(&mut references.report);

        bringing.made = steps
            .gained
            .iter()
            .map(|id| {
                let row = rows.remove(id).unwrap_or_default();
                (made[id], naming.there(*id), row)
            })
            .collect();
        let key_of = |name: &str| world.components().key_named(name);
        bringing.taken = steps
            .taken
            .iter()
            .filter_map(|(id, name)| Some((references.entity(*id)?, key_of(name)?)))
            .collect();
        bringing.hung = steps
            .hung
            .iter()
            .filter_map(|(id, parent)| {
                let parent = parent.and_then(|parent| references.entity(parent));
                Some((references.entity(*id)?, parent))
            })
            .collect();
        bringing.lost = steps
            .lost
            .iter()
            .filter_map(|id| world.entity_with_id(naming.there(*id)))
            .collect();
        bringing.ordered = steps
            .ordered
            .iter()
            .filter_map(|(parent, children)| {
                let children = children
                    .iter()
                    .filter_map(|child| references.entity(*child));
                Some((references.entity(*parent)?, children.collect()))
            })
            .collect();
        for entry in &mut report {
            entry.entity = entry.entity.map(|id| naming.there(id));
        }
        bringing.report = LoadReport { entries: report };
        Ok(bringing)
    }
}

fn refused(message: String) -> LoadFailure {
    LoadFailure {
        message,
        report: LoadReport::default(),
    }
}

#[cfg(test)]
mod tests;
