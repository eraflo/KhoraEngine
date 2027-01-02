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

//! The entities a record lists that an imprint of it lays too, and which of the two stands.
//!
//! No save writes one: a merge of two scenes does, where one side detached an
//! imprint, or moved a member out of it, and the other's link was kept.

use std::collections::{HashMap, HashSet};

use khora_core::ecs::PersistentId;

use super::super::component_registration::registration_named;
use super::super::declared_cells::value_written;
use super::super::record::{same, Record, ReportEntry, ReportKind};
use super::super::scene_record::{ImprintRecord, SceneRecord};
use super::super::sheet::{about, bare, LeafPath};
use super::expanding::Placed;
use super::{LINK, MEMBER};
use crate::scene::load::pages::OwnedComponents;

type Row = OwnedComponents;

/// The entities a record lists that the stamp of one of its imprints has.
pub(super) struct Claimed(HashSet<PersistentId>);

impl Claimed {
    /// Returns those of `record`, `laid` being each of its imprints with its stamp laid out.
    ///
    /// An imprint the sheet of another erases stands when it holds changes of its own.
    pub(super) fn of(record: &SceneRecord, laid: &[(&ImprintRecord, Placed)]) -> Self {
        let listed: HashSet<PersistentId> = record.entities.iter().copied().collect();
        let members = laid.iter().flat_map(|(imprint, stamp)| {
            let members = stamp.base.entities.iter().copied();
            members.filter(|id| *id != imprint.root)
        });
        let mut claimed: HashSet<PersistentId> = members.filter(|id| listed.contains(id)).collect();
        if !claimed.is_empty() {
            let changed = record.imprints.iter().filter(|one| !one.sheet.is_empty());
            let changed: HashSet<PersistentId> = changed.map(|one| one.root).collect();
            let erased = record.imprints.iter().flat_map(|one| &one.sheet.erased);
            for id in erased.filter(|id| changed.contains(id)) {
                claimed.remove(id);
            }
        }
        Self(claimed)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Returns whether an imprint lays the entity `id` as a member of its own.
    pub(super) fn has(&self, id: PersistentId) -> bool {
        self.0.contains(&id)
    }

    /// Returns whether another imprint lays the root of `imprint`: that one's own stands.
    ///
    /// What it differed by is lost, and `report` told so.
    pub(super) fn takes(&self, imprint: &ImprintRecord, report: &mut Vec<ReportEntry>) -> bool {
        let is_taken = self.has(imprint.root);
        if is_taken && !imprint.sheet.is_empty() {
            report.push(about(imprint.root, None, ReportKind::BothChanged));
        }
        is_taken
    }

    /// Gives way to the imprint rooted at `root` for each member of it the record lists too.
    ///
    /// `rows` is what the record holds, `stamp` the imprint's members before its own
    /// changes and `laid` after. `report` tells of one that was neither: what it held is lost,
    /// but for one the imprint erases, which stands as the record has it.
    pub(super) fn give_way(
        &mut self,
        root: PersistentId,
        rows: &mut HashMap<PersistentId, Row>,
        [stamp, laid]: [&HashMap<PersistentId, Row>; 2],
        report: &mut Vec<ReportEntry>,
    ) {
        for (id, was) in stamp {
            if *id == root || !self.has(*id) {
                continue;
            }
            // One the record holds nothing of is an imprint of its own, already told.
            let Some(own) = rows.remove(id) else {
                continue;
            };
            let now = laid.get(id);
            if is_alike(&own, was) || now.is_some_and(|now| is_alike(&own, now)) {
                continue;
            }
            report.push(about(*id, None, ReportKind::BothChanged));
            if now.is_none() {
                self.0.remove(id);
                rows.insert(*id, own);
            }
        }
    }

    /// Returns the entities `record` lists but for those only an imprint may lay.
    pub(super) fn left_of<'r>(
        &'r self,
        record: &'r SceneRecord,
    ) -> impl Iterator<Item = PersistentId> + 'r {
        let entities = record.entities.iter().copied();
        entities.filter(|id| !self.has(*id))
    }
}

/// Returns whether two entities hold the same components, what ties them to an imprint aside.
fn is_alike(a: &Row, b: &Row) -> bool {
    let own = |row: &'_ Row| {
        let own = row
            .iter()
            .filter(|(name, _)| name != LINK && name != MEMBER);
        own.count()
    };
    let mut held = a.iter().filter(|(name, _)| name != LINK && name != MEMBER);
    own(a) == own(b)
        && held.all(|(name, value)| {
            let mut others = b.iter();
            others.any(|(other, held)| name == other && is_same(name, value, held))
        })
}

/// Returns whether `a` and `b`, two values of `component`, are one, whatever files they are from.
fn is_same(component: &str, a: &Record, b: &Record) -> bool {
    if same(a, b) {
        return true;
    }
    if let Some(registration) = registration_named(component) {
        let typing = &(registration.traced)().typing;
        let typed = |value| typing.typed(&LeafPath::default(), bare(value));
        return same(&typed(a), &typed(b));
    }
    let (Some(a), Some(b)) = (fields_of(a), fields_of(b)) else {
        return false;
    };
    let is_held = |(name, value): &(&str, Record)| {
        let mut others = b.iter();
        others.any(|(other, held)| name == other && same(value, held))
    };
    a.len() == b.len() && a.iter().all(is_held)
}

/// Returns the fields of a component a script declares, by name.
fn fields_of(cell: &Record) -> Option<Vec<(&str, Record)>> {
    match cell {
        Record::Struct { fields, .. } => {
            let fields = fields.iter();
            Some(
                fields
                    .map(|(name, value)| (name.as_str(), value_written(value)))
                    .collect(),
            )
        }
        Record::Map(entries) => entries
            .iter()
            .map(|(name, value)| match name {
                Record::Str(name) => Some((name.as_str(), value_written(value))),
                _ => None,
            })
            .collect(),
        _ => None,
    }
}
