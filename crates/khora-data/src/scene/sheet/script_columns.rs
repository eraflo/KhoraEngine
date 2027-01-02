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

//! The columns of components a script declares, brought to one version with the level's.
//!
//! See the book: concepts/saves.md, "A sheet over a level".

use std::collections::{HashMap, HashSet};

use khora_core::ecs::PersistentId;

use super::compose::about;
use super::leaf_path::LeafStep;
use super::{Digest, TraitColumn};
use crate::ecs::{FieldKind, PackedLayout};
use crate::scene::declared::DeclaredRecord;
use crate::scene::declared_cells::{default_of, fitted, layout_of, narrowed, value_written};
use crate::scene::record::{Record, RecordName, ReportEntry, ReportKind};
use crate::scene::scene_record::SceneRecord;

/// The level a sheet's script columns are laid over, and how both declare them.
pub(super) struct ScriptColumns<'r> {
    below: &'r mut SceneRecord,
    /// How the sheet declares them.
    sheet: HashMap<&'r str, Declared>,
    /// How the level does, those it was saved again with since the sheet was taken.
    since: HashMap<String, Declared>,
    /// The page and row of each entity of the level that has components.
    at: HashMap<PersistentId, Vec<(usize, usize)>>,
}

impl<'r> ScriptColumns<'r> {
    /// Creates the columns' reading over `below`.
    ///
    /// `standing` are the declarations `below` is read under, the sheet's own.
    pub(super) fn new(
        below: &'r mut SceneRecord,
        sheet: &'r [DeclaredRecord],
        standing: &[DeclaredRecord],
    ) -> Self {
        let standing: HashSet<&str> = standing.iter().map(|one| one.name.as_str()).collect();
        let since = below.declared.iter();
        let since = since.filter(|one| !standing.contains(one.name.as_str()));
        let since = since.filter_map(|one| Some((one.name.clone(), Declared::of(one)?)));
        let since: HashMap<String, Declared> = since.collect();
        let mut at: HashMap<PersistentId, Vec<(usize, usize)>> = HashMap::new();
        for (index, page) in below.pages.iter().enumerate() {
            if !page.components.iter().any(|name| since.contains_key(name)) {
                continue;
            }
            for (row, id) in page.rows.iter().enumerate() {
                at.entry(*id).or_default().push((index, row));
            }
        }
        let sheet = sheet.iter();
        let sheet = sheet.filter_map(|one| Some((one.name.as_str(), Declared::of(one)?)));
        Self {
            below,
            sheet: sheet.collect(),
            since,
            at,
        }
    }

    /// Returns `column` as the level declares its component today.
    ///
    /// A level saved again since is right about its fields: the sheet's values take their
    /// type, and one that has no field left, or that its field refuses, is left out, reported
    /// `Dropped`. So is one the sheet's own declaration refuses, damage in the file.
    pub(super) fn align(
        &mut self,
        column: TraitColumn,
        report: &mut Vec<ReportEntry>,
    ) -> TraitColumn {
        let [LeafStep::Field(field)] = column.path.0.as_slice() else {
            return column;
        };
        let own = self.sheet.get(column.component.as_str());
        let own = own.and_then(|own| Some((own, own.layout.slot_of(field)?)));
        let mut kept = TraitColumn {
            component: column.component.clone(),
            path: column.path.clone(),
            ..TraitColumn::default()
        };
        let rows = column.rows.iter().zip(&column.below).zip(&column.values);
        for (row, ((id, digest), value)) in rows.enumerate() {
            let (mut value, mut digest, mut widened) = (value_written(value), *digest, false);
            let mut was = column.was.get(row).map(value_written);
            if let Some((own, slot)) = own {
                let Some(fit) = fitted(&own.layout, slot, &value, None) else {
                    report.push(entry(&column, *id, ReportKind::Dropped));
                    continue;
                };
                (value, widened) = fit;
                let since = self.since.get(&column.component);
                let below = since.and_then(|_| fields_mut(self.below, &self.at, *id, &column));
                if let Some((since, below)) = since.zip(below) {
                    let level = Level { since, below };
                    let Some(over) = level.takes(field, (own, slot), &value, digest) else {
                        report.push(entry(&column, *id, ReportKind::Dropped));
                        continue;
                    };
                    value = over.value;
                    digest = over.digest;
                    widened |= over.widened;
                    was = was.map(|was| since.typed(field, (own, slot), &was).unwrap_or(was));
                }
            }
            if widened {
                report.push(entry(&column, *id, ReportKind::Widened));
            }
            kept.rows.push(*id);
            kept.below.push(digest);
            kept.values.push(value);
            kept.was.extend(was);
        }
        kept
    }
}

/// A declaration and the layout it gives.
struct Declared {
    record: DeclaredRecord,
    layout: PackedLayout,
}

impl Declared {
    fn of(record: &DeclaredRecord) -> Option<Self> {
        Some(Self {
            layout: layout_of(record)?,
            record: record.clone(),
        })
    }

    /// Returns `value`, of the slot of `own`, in the type this gives `field`.
    fn typed(&self, field: &str, (own, slot): (&Self, usize), value: &Record) -> Option<Record> {
        let to = self.layout.slot_of(field)?;
        let (value, _) = fitted(&self.layout, to, value, own.layout.ty(slot))?;
        Some(value)
    }
}

/// A component of the level, saved again since the sheet was taken.
struct Level<'l> {
    since: &'l Declared,
    /// The fields it holds.
    below: &'l mut Vec<(RecordName, Record)>,
}

impl Level<'_> {
    /// Returns `value` as the level's `field` takes it, `None` when the level has no such
    /// field or it refuses the value.
    ///
    /// `own` is where the sheet declares the field, and `digest` that of the level's value
    /// when the sheet was taken.
    fn takes(
        self,
        field: &str,
        (own, own_slot): (&Declared, usize),
        value: &Record,
        digest: Digest,
    ) -> Option<Over> {
        let slot = self.since.layout.slot_of(field)?;
        let at = self.below.iter().position(|(name, _)| name == field);
        let at = at.unwrap_or_else(|| {
            let default = default_of(&self.since.record.fields[slot]);
            self.below.push((field.into(), default));
            self.below.len() - 1
        });
        let below = &self.below[at].1;
        let (today, former) = (self.since.layout.ty(slot), own.layout.ty(own_slot));
        let (value, widened) = fitted(&self.since.layout, slot, value, former)?;
        // The level's value unchanged but for its type is the one the sheet was taken over.
        let was = fitted(&own.layout, own_slot, below, today).map(|(was, _)| was);
        let is_int = own.record.fields[own_slot].kind == FieldKind::Int;
        let was = was.or_else(|| narrowed(below).filter(|_| is_int));
        let is_unchanged = was.is_some_and(|was| Digest::of(&was) == digest);
        Some(Over {
            value,
            digest: if is_unchanged {
                Digest::of(below)
            } else {
                digest
            },
            widened,
        })
    }
}

/// A value of the sheet in the type the level gives its field.
struct Over {
    value: Record,
    /// The digest of the level's value when the sheet was taken, in that type.
    digest: Digest,
    widened: bool,
}

/// Returns the fields the level's component `column` is over holds for `entity`.
fn fields_mut<'l>(
    level: &'l mut SceneRecord,
    at: &HashMap<PersistentId, Vec<(usize, usize)>>,
    entity: PersistentId,
    column: &TraitColumn,
) -> Option<&'l mut Vec<(RecordName, Record)>> {
    let (page, row, at) = at.get(&entity)?.iter().find_map(|(page, row)| {
        let components = &level.pages[*page].components;
        let at = components
            .iter()
            .position(|name| *name == column.component)?;
        Some((*page, *row, at))
    })?;
    match &mut **level.pages[page].columns[at].get_mut(row)? {
        Record::Struct { fields, .. } => Some(fields),
        _ => None,
    }
}

fn entry(column: &TraitColumn, id: PersistentId, kind: ReportKind) -> ReportEntry {
    ReportEntry {
        path: column.path.to_string(),
        ..about(id, Some(&column.component), kind)
    }
}
