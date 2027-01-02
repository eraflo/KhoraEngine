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

//! A field newer than a save: each whole component the save holds that lacks it starts at the
//! value the studio gives.

use std::sync::Arc;

use khora_core::ecs::PersistentId;

use super::applying::{read_today, Change};
use super::draft::Draft;
use super::named::name_today;
use super::project::Project;
use super::values::{add_field, is_in, steps, value_at};
use crate::scene::component_registration::{registration_named, ComponentRegistration};
use crate::scene::declared::{plan, DeclaredLoad, DeclaredRecord};
use crate::scene::declared_cells::AsTheyAre;
use crate::scene::record::{Record, ReportEntry, ReportKind, SharedRecord, VariantPayload};
use crate::scene::sheet::Sheet;
use crate::scene::{
    read_scene_file, write_scene_file, Away, CompactEncoding, LoadCatalog, SaveRecord, SceneRecord,
};

/// Has the field at `path` of each `component` of `draft` that lacks it be `value`.
///
/// # Errors
///
/// The field does not take the value.
pub(super) fn start(
    draft: &mut Draft,
    project: &Project<'_>,
    (component, path): (&str, &str),
    value: &Record,
) -> Result<Vec<Change>, String> {
    let start = Start {
        component,
        path,
        value: &as_declared(project.catalog, (component, path), value),
        known: registration_named(component),
        catalog: project.catalog,
    };
    let mut changes = Vec::new();
    for key in draft.keys() {
        let former = draft.sheet(key);
        let mut save = SaveRecord::clone(&former);
        let mut started = Vec::new();
        let own = save.imprints.iter_mut().map(|imprint| &mut imprint.sheet);
        for sheet in own.chain([&mut save.sheet]) {
            start.in_sheet(sheet, &mut started)?;
        }
        if !started.is_empty() {
            draft.set(key, save);
        } else if save != *former {
            draft.set_still(key, save);
        }
        changes.extend(started);
    }
    for away in &mut draft.save.away {
        // What it had as it left: it stands by, as a witness does.
        let mut record = read_scene_file(&away.record).map_err(|error| error.to_string())?;
        let mut started = start.in_record(&mut record)?;
        for imprint in &mut record.imprints {
            start.in_sheet(&mut imprint.sheet, &mut started)?;
        }
        if !started.is_empty() {
            let record = write_scene_file(&record, &CompactEncoding);
            *away = Arc::new(Away {
                record: record.map_err(|error| error.0)?,
                ..Away::clone(away)
            });
        }
    }
    Ok(changes)
}

/// The value a field starts at.
struct Start<'d> {
    /// The component, by its name of today.
    component: &'d str,
    path: &'d str,
    value: &'d Record,
    /// The component's registration, but for one a script declares.
    known: Option<&'static ComponentRegistration>,
    catalog: &'d LoadCatalog,
}

impl Start<'_> {
    /// Starts the field in every whole component `sheet` holds, and notes in `changes` each that
    /// loads from it: a witness only stands by.
    fn in_sheet(&self, sheet: &mut Sheet, changes: &mut Vec<Change>) -> Result<(), String> {
        changes.extend(self.in_record(&mut sheet.drawn)?);
        changes.extend(self.in_record(&mut sheet.added)?);
        self.in_record(&mut sheet.witnesses)?;
        let reader = self.reader(&sheet.declared)?;
        for column in &mut sheet.traits {
            if !column.path.0.is_empty() || name_today(&column.component) != self.component {
                continue;
            }
            for (id, value) in column.rows.iter().zip(&mut column.values) {
                if let Some(started) = self.started(*id, value, &reader, &sheet.declared)? {
                    *value = started;
                    changes.push(self.change(*id));
                }
            }
        }
        Ok(())
    }

    /// Starts the field in every such component of `record`; returns whose.
    fn in_record(&self, record: &mut SceneRecord) -> Result<Vec<Change>, String> {
        let mut changes = Vec::new();
        let reader = self.reader(&record.declared)?;
        for page in &mut record.pages {
            let columns = page.components.iter().zip(&mut page.columns);
            for (_, column) in columns.filter(|(name, _)| name_today(name) == self.component) {
                for (id, cell) in page.rows.iter().zip(column) {
                    if let Some(started) = self.started(*id, cell, &reader, &record.declared)? {
                        *cell = started.into();
                        changes.push(self.change(*id));
                    }
                }
            }
        }
        Ok(changes)
    }

    fn change(&self, entity: PersistentId) -> Change {
        Change {
            entity,
            component: Some(self.component.to_owned()),
            path: self.path.to_owned(),
            was: None,
        }
    }

    /// Returns what reads the component where `declared` are the declarations.
    fn reader(&self, declared: &[DeclaredRecord]) -> Result<Reader, String> {
        if let Some(known) = self.known {
            return Ok(Reader::Rust(known));
        }
        let declared = declared.iter().find(|one| one.name == self.component);
        let live = || self.catalog.declaration_of(self.component);
        let declared = declared.cloned().or_else(live);
        let declared = declared.ok_or_else(|| format!("`{}` is not declared", self.component))?;
        let plan = plan(self.catalog, &declared)?;
        Ok(Reader::Script(Box::new(plan)))
    }

    /// Returns `cell`, the component of `entity`, with the field at the studio's value; `None`
    /// when it was saved.
    ///
    /// # Errors
    ///
    /// The field does not take the value.
    fn started(
        &self,
        entity: PersistentId,
        cell: &Record,
        reader: &Reader,
        declared: &[DeclaredRecord],
    ) -> Result<Option<Record>, String> {
        // One that does not read fails the load, or is dropped by it, which tells why.
        let Ok(said) = reader.read(cell) else {
            return Ok(None);
        };
        let mut lacking = said.iter().filter(|entry| is_lacking(entry, self.path));
        let Some(lacking) = lacking.next() else {
            return Ok(None);
        };
        let given = if lacking.path == self.path {
            self.value.clone()
        } else {
            // What holds the field is new as well: it starts as its type has it, but the field.
            let cell = SharedRecord::from(cell.clone());
            let mut whole = read_today(entity, self.component, &cell, declared)?;
            // Of another variant, or of none: there is no such field to start.
            let Some(field) = value_at(&mut whole, &steps(self.path)) else {
                return Ok(None);
            };
            *field = self.value.clone();
            let holder = value_at(&mut whole, &steps(&lacking.path));
            holder
                .cloned()
                .ok_or_else(|| self.refused("is no field of it"))?
        };
        let mut started = cell.clone();
        if !add_field(&mut started, &steps_as_saved(&lacking.path, &said), given) {
            return Err(self.refused("is no field of it"));
        }
        let said = reader.read(&started);
        let said =
            said.map_err(|error| self.refused(&format!("does not take the value: {error}")))?;
        let is_refused = |entry: &ReportEntry| {
            let is_its = is_in(&entry.path, self.path) || is_in(self.path, &entry.path);
            is_its && matches!(entry.kind, ReportKind::Dropped | ReportKind::Defaulted)
        };
        if said.iter().any(is_refused) {
            return Err(self.refused("does not take the value"));
        }
        Ok(Some(started))
    }

    fn refused(&self, why: &str) -> String {
        format!("`{}` of `{}` {why}", self.path, self.component)
    }
}

/// What reads a component by its type.
enum Reader {
    Rust(&'static ComponentRegistration),
    /// As the world declares it.
    Script(Box<DeclaredLoad>),
}

impl Reader {
    /// Reads `component`; returns what that adapted.
    fn read(&self, component: &Record) -> Result<Vec<ReportEntry>, String> {
        let staged = match self {
            Self::Rust(known) => (known.stage)(component, &mut AsTheyAre),
            Self::Script(plan) => plan.stage_record(component, &mut AsTheyAre),
        };
        let staged = staged.map_err(|error| error.to_string())?;
        Ok(staged.report)
    }
}

/// Returns the steps of `path` as a component names them whose reading `said` which are former.
fn steps_as_saved<'p>(path: &'p str, said: &'p [ReportEntry]) -> Vec<&'p str> {
    let mut at = 0;
    let named = steps(path).into_iter().map(|step| {
        at += step.len();
        let here = &path[..at];
        at += 1;
        let former = said.iter().find_map(|entry| match &entry.kind {
            ReportKind::Renamed { from } if entry.path == here => Some(from.as_str()),
            _ => None,
        });
        former.unwrap_or(step)
    });
    named.collect()
}

/// Returns `value`, plain, as the field at `path` of a component a script declares holds it.
fn as_declared(catalog: &LoadCatalog, (component, path): (&str, &str), value: &Record) -> Record {
    let declared = match registration_named(component) {
        Some(_) => None,
        None => catalog.declaration_of(component),
    };
    let fields = declared.iter().flat_map(|declared| &declared.fields);
    let mut fields = fields.filter(|field| field.name == path);
    let Some(Record::Variant {
        enum_name,
        variant,
        payload: VariantPayload::Newtype(_),
    }) = fields.next().map(|field| &field.default)
    else {
        return value.clone();
    };
    let is_whole = match value {
        Record::Variant { .. } => true,
        // As a text writes the variant.
        Record::Map(entries) => {
            matches!(&entries[..], [(Record::Str(key), _)] if *variant == *key)
        }
        _ => false,
    };
    if is_whole {
        return value.clone();
    }
    Record::Variant {
        enum_name: enum_name.clone(),
        variant: variant.clone(),
        payload: VariantPayload::Newtype(Box::new(value.clone())),
    }
}

/// Returns whether `entry` says the field at `path` was not saved, or what holds it was not.
fn is_lacking(entry: &ReportEntry, path: &str) -> bool {
    entry.kind == ReportKind::Defaulted && !entry.path.is_empty() && is_in(path, &entry.path)
}
