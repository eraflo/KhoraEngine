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

//! A script component's cells as files hold them: each field by name, each value with its type.
//!
//! Records saved under several versions of one script meet when an imprint or a game save
//! is laid. Read under one declaration they would lose what it lacks, so they are merged
//! as they are; the world that loads the result reads each field as it declares it.
//! See the book: concepts/saves.md, "A sheet over a level".

use std::collections::{HashMap, HashSet};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_core::script::{ErgonType, ScriptValue};

use super::component_registration::{registration_named, Kept};
use super::declared::{DeclaredFieldRecord, DeclaredRecord};
use super::load::pages::Pages;
use super::record::{
    from_record, to_record, EntityRef, Record, RecordError, ReferenceReader, ReferenceWriter,
    ReportEntry, ReportKind,
};
use super::retired::is_retired;
use super::scene_record::{PageRecord, SceneRecord};
use crate::ecs::{ComponentProvenance, PackedField, PackedLayout};
use crate::scene::load::pages::OwnedComponents;

/// The bits of the entity a reference to nothing is read as.
const NOTHING: u64 = u64::MAX;

/// The script components of a record, by entity.
pub(super) type DeclaredCells = HashMap<PersistentId, OwnedComponents>;

/// A record, its script components set apart.
pub(super) struct SetApart {
    /// The record without them.
    pub(super) rest: SceneRecord,
    pub(super) cells: DeclaredCells,
    /// What reading them adapted.
    pub(super) report: Vec<ReportEntry>,
}

/// Returns `record` without its script components, and those, each value written as this
/// build writes it.
///
/// A component is a script's when `record` or `under` declares it. A reference to an
/// entity not `among` those listed becomes one to nothing, and a value the declaration it
/// was saved under refuses becomes the field's default, said in the report. `None` when
/// `record` has none, or is damaged: read whole, it is refused for what is wrong with it.
pub(super) fn set_apart(
    record: &SceneRecord,
    among: &HashSet<PersistentId>,
    kept: Kept,
    under: &[DeclaredRecord],
) -> Option<SetApart> {
    let declared: HashMap<&str, &DeclaredRecord> = under
        .iter()
        .chain(&record.declared)
        .filter(|one| registration_named(&one.name).is_none() && !is_retired(&one.name))
        .map(|one| (one.name.as_str(), one))
        .collect();
    let is_apart = |name: &String| declared.contains_key(name.as_str());
    if !record
        .pages
        .iter()
        .any(|page| page.components.iter().any(is_apart))
    {
        return None;
    }
    let mut cells = DeclaredCells::new();
    let mut report = Vec::new();
    let mut pages = Vec::with_capacity(record.pages.len());
    for page in &record.pages {
        let is_even = page.columns.iter().all(|it| it.len() == page.rows.len());
        if !is_even || page.components.len() != page.columns.len() {
            return None;
        }
        let mut rest = PageRecord {
            rows: page.rows.clone(),
            components: Vec::new(),
            columns: Vec::new(),
        };
        for (name, column) in page.components.iter().zip(&page.columns) {
            let Some(declared) = declared.get(name.as_str()) else {
                rest.components.push(name.clone());
                rest.columns.push(column.clone());
                continue;
            };
            let reading = Reading::of(declared, among);
            for (id, cell) in page.rows.iter().zip(column) {
                let held = cells.entry(*id).or_default();
                if !among.contains(id) || held.iter().any(|(known, _)| known == name) {
                    return None;
                }
                // Runtime state a game save resumes from is no part of a scene.
                if kept == Kept::Game || !declared.resumable {
                    held.push((name.clone(), reading.cell(*id, cell, &mut report).into()));
                }
            }
        }
        if !rest.components.is_empty() {
            pages.push(rest);
        }
    }
    let rest = SceneRecord {
        entities: record.entities.clone(),
        pages,
        imprints: Vec::new(),
        declared: record
            .declared
            .iter()
            .filter(|one| !is_apart(&one.name))
            .cloned()
            .collect(),
    };
    Some(SetApart {
        rest,
        cells,
        report,
    })
}

/// Returns the pages of `record` with `cells` put back on its entities.
pub(super) fn put_back(record: SceneRecord, mut cells: DeclaredCells) -> Vec<PageRecord> {
    let mut held: DeclaredCells = HashMap::with_capacity(record.entities.len());
    for page in record.pages {
        for (name, column) in page.components.into_iter().zip(page.columns) {
            for (id, value) in page.rows.iter().zip(column) {
                held.entry(*id).or_default().push((name.clone(), value));
            }
        }
    }
    let mut pages = Pages::default();
    for id in &record.entities {
        let mut components = held.remove(id).unwrap_or_default();
        components.extend(cells.remove(id).into_iter().flatten());
        pages.push(*id, components);
    }
    pages.pages
}

/// Returns `value`, a field's, as this build writes it; as it is when it does not read.
pub(super) fn value_written(value: &Record) -> Record {
    from_record::<ScriptValue>(value, &mut AsTheyAre)
        .and_then(|value| to_record(&value, &mut AsTheyAre))
        .unwrap_or_else(|_| value.clone())
}

/// Returns what a new row holds in `field`.
pub(super) fn default_of(field: &DeclaredFieldRecord) -> Record {
    value_written(&field.default)
}

/// Reads the components of `record` that `to` declares as a world declaring them so does.
///
/// Each cell then has the fields `to` gives it and no other, a missing or refused one at
/// its default.
pub(super) fn conform(record: &mut SceneRecord, to: &[DeclaredRecord]) {
    for target in to {
        let Some(own) = record
            .declared
            .iter_mut()
            .find(|own| own.name == target.name)
        else {
            continue;
        };
        let Some(layout) = layout_of(target) else {
            continue;
        };
        let defaults: Vec<Record> = target.fields.iter().map(default_of).collect();
        let is_same = own == target;
        let from = std::mem::replace(own, target.clone());
        let cells = record.pages.iter_mut().flat_map(|page| {
            let at = page.components.iter().position(|name| *name == target.name);
            at.map(|at| &mut page.columns[at]).into_iter().flatten()
        });
        for cell in cells {
            let Record::Struct { fields, .. } = &mut **cell else {
                continue;
            };
            if is_same && fields.len() == target.fields.len() {
                continue;
            }
            let mut held = std::mem::take(fields);
            for (slot, field) in target.fields.iter().enumerate() {
                let at = held.iter().position(|(name, _)| *name == field.name);
                let ty = from.field(&field.name).and_then(|from| from.ty.as_ref());
                let value = at.map(|at| held.swap_remove(at).1);
                let value = value.and_then(|value| fitted(&layout, slot, &value, ty));
                let value = value.map_or_else(|| defaults[slot].clone(), |(value, _)| value);
                fields.push((field.name.clone().into(), value));
            }
        }
    }
}

/// Returns `value`, of a field typed `from`, as field `slot` of `layout` holds it, and
/// whether it was widened.
///
/// By the rule a load reads it by. `None` when the field refuses it.
pub(super) fn fitted(
    layout: &PackedLayout,
    slot: usize,
    value: &Record,
    from: Option<&ErgonType>,
) -> Option<(Record, bool)> {
    let value: ScriptValue = from_record(value, &mut AsTheyAre).ok()?;
    let (value, widened) = layout.fit_from(slot, &value, from).ok()?;
    Some((to_record(&value, &mut AsTheyAre).ok()?, widened))
}

/// Returns `value`, a field's, as the `int` it was before the field became a `float`.
///
/// `None` when it is no whole number a `float` holds exactly.
pub(super) fn narrowed(value: &Record) -> Option<Record> {
    let ScriptValue::Float(float) = from_record(value, &mut AsTheyAre).ok()? else {
        return None;
    };
    // Past the range of an `int` the cast stops at its end, which does not read back.
    let int = float as i64;
    ErgonType::exact_float(int).filter(|exact| *exact == float)?;
    to_record(&ScriptValue::Int(int), &mut AsTheyAre).ok()
}

/// Returns the layout `declared` gives, `None` when it is not a sound one: the load says why.
pub(super) fn layout_of(declared: &DeclaredRecord) -> Option<PackedLayout> {
    let packed = declared.fields.iter().map(|field| {
        Some(PackedField {
            name: field.name.clone(),
            kind: field.kind,
            default: from_record(&field.default, &mut AsTheyAre).ok()?,
        })
    });
    let types = declared.fields.iter().map(|field| field.ty.clone());
    let packed = packed.collect::<Option<_>>()?;
    let mut layout = PackedLayout::with_types(packed, types.collect()).ok()?;
    if declared.resumable {
        // The engine wrote it: its numbers that are not finite are values.
        layout.kept_for(ComponentProvenance::Runtime);
    }
    Some(layout)
}

/// How the cells of one component of a record are read.
struct Reading<'d> {
    declared: &'d DeclaredRecord,
    /// What the declaration they were saved under takes, where it is a sound one.
    layout: Option<PackedLayout>,
    among: &'d HashSet<PersistentId>,
}

impl<'d> Reading<'d> {
    fn of(declared: &'d DeclaredRecord, among: &'d HashSet<PersistentId>) -> Self {
        Self {
            declared,
            layout: layout_of(declared),
            among,
        }
    }

    /// Returns `cell`, of `entity`, as a struct of fields, each as this build writes it.
    ///
    /// One that is no list of fields, or holds what is no value, stays as it is: the load
    /// of it says so.
    fn cell(&self, entity: PersistentId, cell: &Record, report: &mut Vec<ReportEntry>) -> Record {
        let fields: Vec<(&str, &Record)> = match cell {
            Record::Struct { fields, .. } => fields
                .iter()
                .map(|(name, value)| (name.as_str(), value))
                .collect(),
            Record::Map(entries) => {
                let named = entries.iter().map(|(name, value)| match name {
                    Record::Str(name) => Some((name.as_str(), value)),
                    _ => None,
                });
                match named.collect::<Option<_>>() {
                    Some(fields) => fields,
                    None => return cell.clone(),
                }
            }
            Record::Unit | Record::UnitStruct { .. } => Vec::new(),
            _ => return cell.clone(),
        };
        let fields = fields.into_iter().map(|(name, value)| {
            let (value, adapted) = self.field(name, value);
            report.extend(adapted.map(|kind| ReportEntry {
                entity: Some(entity),
                component: Some(self.declared.name.clone()),
                path: name.to_owned(),
                kind,
            }));
            (name.into(), value)
        });
        Record::Struct {
            name: self.declared.name.clone().into(),
            fields: fields.collect(),
        }
    }

    /// Returns `value` as the field `name` it was saved in holds it, and what that adapted.
    fn field(&self, name: &str, value: &Record) -> (Record, Option<ReportKind>) {
        let Ok(read) = from_record::<ScriptValue>(value, &mut Among(self.among)) else {
            return (value.clone(), None);
        };
        let slot = self.layout.as_ref().and_then(|layout| {
            let slot = layout.slot_of(name)?;
            Some((layout, slot))
        });
        let (read, adapted) = match slot.map(|(layout, slot)| layout.fit(slot, &read)) {
            Some(Some((fit, widened))) => (fit, widened.then_some(ReportKind::Widened)),
            Some(None) => {
                let default = self.declared.field(name).map(default_of);
                return (
                    default.unwrap_or_else(|| value.clone()),
                    Some(ReportKind::Dropped),
                );
            }
            None => (read, None),
        };
        let written = to_record(&read, &mut AsTheyAre);
        (written.unwrap_or_else(|_| value.clone()), adapted)
    }
}

/// Reads and writes an entity as the reference it is, no world holding it.
pub(super) struct AsTheyAre;

impl ReferenceReader for AsTheyAre {
    fn read_entity(&mut self, reference: EntityRef) -> Result<EntityId, RecordError> {
        let bits = match reference {
            EntityRef::Id(id) => id.to_bits(),
            EntityRef::Outside => NOTHING,
        };
        Ok(EntityId {
            index: (bits >> 32) as u32,
            generation: bits as u32,
        })
    }
}

impl ReferenceWriter for AsTheyAre {
    fn write_entity(&mut self, entity: EntityId) -> EntityRef {
        match u64::from(entity.index) << 32 | u64::from(entity.generation) {
            NOTHING => EntityRef::Outside,
            bits => EntityRef::Id(PersistentId::from_bits(bits)),
        }
    }
}

/// Reads as [`AsTheyAre`] a reference to one of these, and any other as one to nothing.
struct Among<'a>(&'a HashSet<PersistentId>);

impl ReferenceReader for Among<'_> {
    fn read_entity(&mut self, reference: EntityRef) -> Result<EntityId, RecordError> {
        AsTheyAre.read_entity(match reference {
            EntityRef::Id(id) if self.0.contains(&id) => reference,
            _ => EntityRef::Outside,
        })
    }
}
