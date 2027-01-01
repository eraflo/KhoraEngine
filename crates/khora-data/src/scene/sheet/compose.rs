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

//! Laying a sheet over a level, which may have moved since the sheet was taken.

use std::collections::{HashMap, HashSet};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use super::child_order::place;
use super::hierarchy::{children_of, listed, named_by, undo_loops, PARENT};
use super::leaves::{leaf_mut, walk};
use super::merging::Merging;
use super::rules::Rules;
use super::tolerance::is_a_nudge;
use super::{Sheet, TraitColumn};
use crate::ecs::{Fates, Parent, SerializableParent};
use crate::scene::component_registration::{registration_named, ComponentRegistration};
use crate::scene::declared::described;
use crate::scene::pages::OwnedComponents;
use crate::scene::pages::{component, components_of, owned, Components, Pages};
use crate::scene::record::SharedRecord;
use crate::scene::record::{
    same, to_record, Digest, EntityRef, Record, RecordError, ReferenceReader, ReferenceWriter,
    ReportEntry, ReportKind,
};
use crate::scene::scene_record::SceneRecord;

impl Sheet {
    /// Returns the entities the sheet hangs from another than the level does, or makes.
    pub(in crate::scene) fn hung(&self) -> impl Iterator<Item = PersistentId> + '_ {
        let columns = self.traits.iter();
        let hung = columns.filter(|column| column.component == PARENT);
        let given = self.added.pages.iter();
        let given = given.filter(|page| page.components.iter().any(|name| name == PARENT));
        hung.flat_map(|column| &column.rows)
            .chain(given.flat_map(|page| &page.rows))
            .chain(&self.drawn.entities)
            .copied()
    }

    /// Returns the entities of its level that the sheet hangs from another, each with whom.
    pub(in crate::scene) fn parents(
        &self,
    ) -> impl Iterator<Item = (PersistentId, PersistentId)> + '_ {
        let columns = self.traits.iter();
        let columns = columns.filter(|column| column.component == PARENT);
        let moved = columns.flat_map(|column| column.rows.iter().copied().zip(&column.values));
        let moved = moved.filter_map(|(id, parent)| Some((id, named_by(parent)?)));
        let added = components_of(&self.added).into_iter();
        let added = added.filter_map(|(id, held)| Some((id, named_by(component(&held, PARENT)?)?)));
        moved.chain(added)
    }

    /// Returns whom of its level the sheet hangs elsewhere, and whom it erases.
    pub(in crate::scene) fn fates(&self) -> Fates {
        let let_go = self.removed.iter();
        let let_go = let_go.filter(|removed| removed.components.iter().any(|name| name == PARENT));
        let let_go = let_go.map(|removed| removed.entity);
        Fates {
            hung: self.hung().chain(let_go).collect(),
            erased: self.erased.iter().copied().collect(),
        }
    }

    /// Returns `below` with the sheet laid over it, and what the two disagreed on.
    ///
    /// `below` is a record as this build reads it, entities in capture order;
    /// so is the record returned.
    pub fn over(&self, below: &SceneRecord) -> (SceneRecord, Vec<ReportEntry>) {
        let mut laying = Laying::new(self, below);
        laying.give();
        for column in &self.traits {
            laying.lay(column);
        }
        laying.refuse_unusable();
        let parents = laying.settle_hierarchy();

        let mut children = children_of(&laying.entities, |id| parents.get(&id).copied());
        for order in &self.orders {
            if let Some(children) = children.get_mut(&order.parent) {
                place(children, &order.placed);
            }
        }
        let entities = listed(&laying.entities, &children);
        let mut pages = Pages::default();
        for id in &entities {
            pages.push(*id, laying.held.remove(id).unwrap_or_default());
        }
        // The last one wins: a component is what the level declares today.
        let declared = [
            &self.declared,
            &self.drawn.declared,
            &self.added.declared,
            &below.declared,
        ];
        let record = SceneRecord {
            entities,
            imprints: Vec::new(),
            declared: described(&pages.pages, declared.into_iter().flatten()),
            pages: pages.pages,
        };
        (record, laying.report)
    }
}

/// Reads each entity as one of its own, so a check that compares two tells them apart.
///
/// No world holds them: the value is read to be checked, never kept.
pub(in crate::scene) struct Apart;

impl ReferenceReader for Apart {
    fn read_entity(&mut self, reference: EntityRef) -> Result<EntityId, RecordError> {
        let bits = match reference {
            EntityRef::Id(id) => id.to_bits(),
            EntityRef::Outside => u64::MAX,
        };
        Ok(EntityId {
            index: (bits >> 32) as u32,
            generation: bits as u32,
        })
    }
}

/// A level with a sheet being laid over it.
struct Laying<'r> {
    sheet: &'r Sheet,
    /// The level's own components.
    level: HashMap<PersistentId, Components<'r>>,
    /// The level's entities, in its order.
    level_entities: &'r [PersistentId],
    /// The entities left, the level's in its order, then those the sheet makes.
    entities: Vec<PersistentId>,
    /// What each entity holds so far.
    held: HashMap<PersistentId, OwnedComponents>,
    erased: HashSet<PersistentId>,
    /// The checked components a trait and the level both moved, in the order met.
    both_moved: Vec<(PersistentId, &'r str)>,
    /// The entities, and components of one, the level lacks, already said.
    said: HashSet<(PersistentId, Option<&'r str>)>,
    report: Vec<ReportEntry>,
}

impl<'r> Laying<'r> {
    fn new(sheet: &'r Sheet, below: &'r SceneRecord) -> Self {
        let level = components_of(below);
        let erased: HashSet<PersistentId> = sheet.erased.iter().copied().collect();
        let entities: Vec<PersistentId> = below
            .entities
            .iter()
            .filter(|id| !erased.contains(id))
            .copied()
            .collect();
        let held = entities
            .iter()
            .map(|id| (*id, level.get(id).map(owned).unwrap_or_default()))
            .collect();
        Self {
            sheet,
            level,
            level_entities: &below.entities,
            entities,
            held,
            erased,
            both_moved: Vec::new(),
            said: HashSet::new(),
            report: Vec::new(),
        }
    }

    /// Takes off, puts on and makes what the sheet does, whole.
    fn give(&mut self) {
        let sheet = self.sheet;
        for removed in &sheet.removed {
            if let Some(held) = self.held.get_mut(&removed.entity) {
                held.retain(|(name, _)| !removed.components.contains(name));
            }
        }
        let added = components_of(&sheet.added);
        for id in &sheet.added.entities {
            let Some(held) = self.held.get_mut(id) else {
                self.say_gone(*id, None);
                continue;
            };
            for (name, value) in added.get(id).into_iter().flatten() {
                match held.iter_mut().find(|(known, _)| known == name) {
                    Some((_, today)) if same(today, value) => {}
                    Some((_, today)) => {
                        *today = (*value).clone();
                        self.report
                            .push(about(*id, Some(name), ReportKind::BothChanged));
                    }
                    None => held.push(((*name).to_owned(), (*value).clone())),
                }
            }
        }
        let drawn = components_of(&sheet.drawn);
        for id in &sheet.drawn.entities {
            let components = drawn.get(id).map(owned).unwrap_or_default();
            let Some(today) = self.held.insert(*id, components) else {
                self.entities.push(*id);
                continue;
            };
            if !same_components(&today, &self.held[id]) {
                self.report.push(about(*id, None, ReportKind::BothChanged));
            }
        }
    }

    /// Lays the values of one trait column.
    fn lay(&mut self, column: &'r TraitColumn) {
        let name = column.component.as_str();
        let registration = registration_named(name);
        // As it was declared when the sheet was taken, which kept what the rule needs.
        let rules = Rules::of(name, &self.sheet.declared);
        let checked = registration.is_some_and(|registration| registration.check.is_some());
        let digests = column.below.iter();
        for (row, ((id, held), digest)) in column
            .rows
            .iter()
            .zip(&column.values)
            .zip(digests)
            .enumerate()
        {
            let Some(components) = self.held.get_mut(id) else {
                self.say_gone(*id, None);
                continue;
            };
            let Some((_, value)) = components.iter_mut().find(|(known, _)| known == name) else {
                // No parent is a place too: the level moved the entity among the
                // roots, it did not take a value away.
                if name != PARENT {
                    self.say_gone(*id, Some(name));
                } else if let Some(parent) = hung_from(held) {
                    components.push((PARENT.to_owned(), parent));
                    self.report
                        .push(about(*id, Some(name), ReportKind::BothChanged));
                }
                continue;
            };
            let Some(today) = leaf_mut(value, &column.path) else {
                self.report.push(ReportEntry {
                    path: column.path.to_string(),
                    ..about(*id, Some(name), ReportKind::RemovedFromScene)
                });
                continue;
            };
            if Digest::of(today) == *digest {
                *today = held.clone();
            } else {
                let merging = Merging::of(rules, &column.path, today);
                let (merged, disagree) = merging.merged(column.was.get(row), held, today);
                *today = merged;
                if disagree {
                    self.report.push(ReportEntry {
                        path: column.path.to_string(),
                        ..about(*id, Some(name), ReportKind::BothChanged)
                    });
                }
            }
            if checked {
                self.both_moved.push((*id, name));
            }
        }
    }

    /// Notes that the level lacks `entity`, or its `component`: once for all it held.
    fn say_gone(&mut self, entity: PersistentId, component: Option<&'r str>) {
        if !self.erased.contains(&entity) && self.said.insert((entity, component)) {
            self.report
                .push(about(entity, component, ReportKind::RemovedFromScene));
        }
    }

    /// Puts back the sheet's whole component where the merge broke its check.
    ///
    /// Broken by the merge alone: a problem the level or the sheet already had is theirs.
    fn refuse_unusable(&mut self) {
        let witnesses = components_of(&self.sheet.witnesses);
        let mut met = HashSet::new();
        let mut refused = Vec::new();
        for (id, name) in std::mem::take(&mut self.both_moved) {
            if !met.insert((id, name)) {
                continue;
            }
            let sides = (
                witnesses.get(&id).and_then(|held| component(held, name)),
                self.level.get(&id).and_then(|held| component(held, name)),
                registration_named(name),
            );
            let (Some(witness), Some(today), Some(registration)) = sides else {
                continue;
            };
            let Some((_, merged)) = self
                .held
                .get_mut(&id)
                .and_then(|held| held.iter_mut().find(|(known, _)| known == name))
            else {
                continue;
            };
            if same(merged, witness) || !is_broken(registration, merged, [witness, today]) {
                continue;
            }
            // Nothing but nudges the sheet left out: the witness is the merge.
            let mut nudges = true;
            let rules = Rules::derived(registration.merge);
            walk(rules, merged, witness, &mut |path, a, b| {
                nudges &= is_a_nudge(rules, path, a, b);
            });
            *merged = witness.clone();
            if !nudges {
                refused.push((id, name));
            }
        }
        refuse(&mut self.report, &refused);
    }

    /// Undoes the moves that close a loop, drops what hangs from an erased
    /// entity, and returns the parent of each entity left that has one.
    ///
    /// An entity whose parent is not there is a root.
    fn settle_hierarchy(&mut self) -> HashMap<PersistentId, PersistentId> {
        let mut parents: HashMap<PersistentId, PersistentId> = self
            .held
            .iter()
            .filter_map(|(id, held)| {
                let (_, parent) = held.iter().find(|(name, _)| name == PARENT)?;
                Some((*id, named_by(parent)?))
            })
            .filter(|(_, parent)| self.held.contains_key(parent) || self.erased.contains(parent))
            .collect();
        let of_level: HashSet<PersistentId> = self.level_entities.iter().copied().collect();
        let moved = self.sheet.hung().filter(|id| of_level.contains(id));
        let undone = undo_loops(&self.entities, &mut parents, moved.collect(), |id| {
            named_by(component(self.level.get(&id)?, PARENT)?)
                .filter(|parent| self.held.contains_key(parent) || self.erased.contains(parent))
        });
        for entity in &undone {
            self.take_back_parent(*entity);
        }

        // Whether each entity goes with an erased one, once known.
        let mut gone: HashMap<PersistentId, bool> =
            self.erased.iter().map(|id| (*id, true)).collect();
        for start in &self.entities {
            let mut chain = HashSet::new();
            let mut at = Some(*start);
            let fate = loop {
                let Some(id) = at else { break false };
                if let Some(known) = gone.get(&id) {
                    break *known;
                }
                // A loop the level itself holds hangs from nothing erased.
                if !chain.insert(id) {
                    break false;
                }
                at = parents.get(&id).copied();
            };
            gone.extend(chain.into_iter().map(|id| (id, fate)));
        }

        let taken_back: Vec<_> = undone.into_iter().map(|id| (id, PARENT)).collect();
        refuse(&mut self.report, &taken_back);
        self.entities.retain(|id| !gone[id]);
        self.held.retain(|id, _| !gone[id]);
        self.say_lost(&gone);
        parents
    }

    /// Hangs `entity` from what the level hangs it from again.
    fn take_back_parent(&mut self, entity: PersistentId) {
        let today = self
            .level
            .get(&entity)
            .and_then(|held| component(held, PARENT));
        if let Some(held) = self.held.get_mut(&entity) {
            held.retain(|(name, _)| name != PARENT);
            held.extend(today.map(|parent| (PARENT.to_owned(), parent.clone())));
        }
    }

    /// Says which entities the sheet made or changed went with an erased one,
    /// the level having hung them from it since.
    fn say_lost(&mut self, gone: &HashMap<PersistentId, bool>) {
        let sheet = self.sheet;
        let touched: Vec<PersistentId> = sheet
            .drawn
            .entities
            .iter()
            .chain(&sheet.added.entities)
            .chain(sheet.traits.iter().flat_map(|column| &column.rows))
            .filter(|id| gone.get(id) == Some(&true) && !self.erased.contains(id))
            .copied()
            .collect();
        if touched.is_empty() {
            return;
        }
        let lost: HashSet<PersistentId> = touched.iter().copied().collect();
        self.report
            .retain(|entry| entry.entity.is_none_or(|entity| !lost.contains(&entity)));
        for id in touched {
            if self.said.insert((id, None)) {
                self.report
                    .push(about(id, None, ReportKind::RemovedFromScene));
            }
        }
    }
}

/// Returns an entry on a whole component of `entity`, or on the entity itself.
pub(in crate::scene) fn about(
    entity: PersistentId,
    component: Option<&str>,
    kind: ReportKind,
) -> ReportEntry {
    ReportEntry {
        entity: Some(entity),
        component: component.map(str::to_owned),
        path: String::new(),
        kind,
    }
}

/// Says in `report` that the merges of these components were refused, in place of what
/// else was said of them.
pub(in crate::scene) fn refuse(report: &mut Vec<ReportEntry>, refused: &[(PersistentId, &str)]) {
    if refused.is_empty() {
        return;
    }
    let whole: HashSet<(PersistentId, &str)> = refused.iter().copied().collect();
    report.retain(|entry| {
        let place = entry.entity.zip(entry.component.as_deref());
        place.is_none_or(|place| !whole.contains(&place))
    });
    let refusal =
        |(id, name): &(PersistentId, &str)| about(*id, Some(name), ReportKind::MergeRefused);
    report.extend(refused.iter().map(refusal));
}

/// Returns a `Parent` component written as a save writes it, naming what `parent` refers to.
///
/// `None` when it names no entity the sheet knew: the entity is a root.
fn hung_from(parent: &Record) -> Option<SharedRecord> {
    match parent {
        Record::Entity(EntityRef::Id(id)) => parent_to(*id),
        _ => None,
    }
}

/// Returns the `Parent` component that names `id`, written as a save writes it.
pub(in crate::scene) fn parent_to(id: PersistentId) -> Option<SharedRecord> {
    /// Writes every entity as the one reference it holds.
    struct Only(EntityRef);
    impl ReferenceWriter for Only {
        fn write_entity(&mut self, _: EntityId) -> EntityRef {
            self.0
        }
    }
    to_record(
        &SerializableParent::from(Parent::default()),
        &mut Only(EntityRef::Id(id)),
    )
    .ok()
    .map(Into::into)
}

/// Returns whether two entities hold the same components, whatever their order.
pub(in crate::scene) fn same_components(
    a: &[(String, SharedRecord)],
    b: &[(String, SharedRecord)],
) -> bool {
    a.len() == b.len()
        && a.iter().all(|(name, value)| {
            b.iter()
                .any(|(known, other)| known == name && same(value, other))
        })
}

/// Returns whether the engine cannot use `merged` for a reason neither of `sides` has.
pub(in crate::scene) fn is_broken(
    registration: &ComponentRegistration,
    merged: &Record,
    sides: [&Record; 2],
) -> bool {
    let Some(problems) = unusable(registration, merged) else {
        // One side alone may be past reading too: then neither is better.
        return unusable(registration, sides[0]).is_some();
    };
    if problems.is_empty() {
        return false;
    }
    let known: Vec<String> = sides
        .into_iter()
        .filter_map(|side| unusable(registration, side))
        .flatten()
        .collect();
    problems.iter().any(|path| !known.contains(path))
}

/// Returns the paths of what the engine cannot use in `record`, `None` when it does not read.
fn unusable(registration: &ComponentRegistration, record: &Record) -> Option<Vec<String>> {
    let staged = (registration.stage)(record, &mut Apart).ok()?;
    Some(
        staged
            .report
            .into_iter()
            .filter(|entry| matches!(entry.kind, ReportKind::Unusable { .. }))
            .map(|entry| entry.path)
            .collect(),
    )
}
