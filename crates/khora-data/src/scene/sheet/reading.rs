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

//! Reading a sheet an older build wrote: each of its parts in the form this build writes.
//!
//! See the book: concepts/saves.md, "A sheet over a level".

use std::collections::{HashMap, HashSet};

use khora_core::ecs::PersistentId;

use super::compose::about;
use super::leaf_path::LeafPath;
use super::leaves::leaf_mut;
use super::names_today::{today_of, Today};
use super::script_columns::ScriptColumns;
use super::{named_by, undo_loops, Digest, RemovedComponents, Sheet, TraitColumn, PARENT};
use crate::scene::apply::LoadFailure;
use crate::scene::asset_kinds::read_as;
use crate::scene::component_registration::{registration_named, Kept};
use crate::scene::declared::DeclaredRecord;
use crate::scene::declared_cells::conform;
use crate::scene::declared_cells::AsTheyAre;
use crate::scene::entity_refs::with_named;
use crate::scene::load::pages::OwnedComponents;
use crate::scene::load::pages::{component, components_of, Components, Pages};
use crate::scene::record::SharedRecord;
use crate::scene::record::{Record, ReportEntry, ReportKind};
use crate::scene::retired::is_retired;
use crate::scene::save::{about_what_loads, as_held};
use crate::scene::scene_record::SceneRecord;

/// The components of a level, by entity.
type Level<'r> = HashMap<PersistentId, Components<'r>>;

/// A row of one of the columns, by the column's place among them.
type Row = (usize, PersistentId);

/// A component of an entity: what a value read back is found by.
type Owner = (PersistentId, String);

impl Sheet {
    /// Returns `below` with the sheet laid over it, both read as this build reads them.
    ///
    /// The level's values may name the entities of `outside`, which are not in it. The report
    /// says what reading them adapted and what the two disagreed on, of what the record
    /// returned holds.
    ///
    /// # Errors
    /// The level or the sheet cannot be read.
    pub(in crate::scene) fn read_over(
        &self,
        below: &SceneRecord,
        outside: &[PersistentId],
    ) -> Result<(SceneRecord, Vec<ReportEntry>), LoadFailure> {
        let among = [&*below.entities, outside].concat();
        let (mut held, said) = as_held(below, among, Kept::Scene, &[])?;
        if !outside.is_empty() {
            let outside: HashSet<&PersistentId> = outside.iter().collect();
            held.entities.retain(|id| !outside.contains(id));
        }
        self.over_held(held, said.entries)
    }

    /// Does [`read_over`](Self::read_over) for a level already read, `of_level` being what
    /// that adapted.
    ///
    /// # Errors
    /// The sheet cannot be read.
    pub(in crate::scene) fn over_held(
        &self,
        mut below: SceneRecord,
        of_level: Vec<ReportEntry>,
    ) -> Result<(SceneRecord, Vec<ReportEntry>), LoadFailure> {
        let standing = self.standing_over(&below.declared);
        conform(&mut below, &standing);
        let (sheet, of_sheet) = self.as_read(&mut below, &standing)?;
        let (record, disagreed) = sheet.over(&below);
        // The load of the record says these, where they land: a value one of
        // the two holds broken may be mended by the other.
        let said = of_level.into_iter().chain(of_sheet);
        let said = said.filter(|entry| {
            entry.kind != ReportKind::DeadReference
                && !matches!(entry.kind, ReportKind::Unusable { .. })
        });
        let report = about_what_loads(&record, said.chain(disagreed));
        Ok((record, report))
    }

    /// Returns the sheet as this build would write it over `below`, and what that adapted.
    ///
    /// A column holds a piece of a component, which no type reads alone: each is put into
    /// the level's own component, read whole, and taken out again. A script's values say
    /// their own type, and `standing` are the declarations `below` is already read under.
    ///
    /// # Errors
    /// A component no one knows, or a value today's type cannot read.
    fn as_read(
        &self,
        below: &mut SceneRecord,
        standing: &[DeclaredRecord],
    ) -> Result<(Sheet, Vec<ReportEntry>), LoadFailure> {
        let whole = self.traits.iter().try_for_each(TraitColumn::check);
        whole.map_err(LoadFailure::new)?;
        let level = components_of(below);
        let mut report = Vec::new();
        let mut traits = Vec::with_capacity(self.traits.len());
        for column in &self.traits {
            traits.extend(self.named_today(column, below, &level, &mut report)?);
        }
        let is_rust = |column: &TraitColumn| registration_named(&column.component).is_some();
        let (mut traits, scripts): (Vec<_>, Vec<_>) = traits.into_iter().partition(is_rust);
        read_values(&mut traits, &level, below, &mut report)?;
        if !scripts.is_empty() {
            let mut columns = ScriptColumns::new(below, &self.declared, standing);
            let scripts = scripts.into_iter();
            traits.extend(scripts.map(|column| columns.align(column, &mut report)));
        }
        // A component the level was saved again with is what the level says, but for how its
        // fields merge: the sheet kept what its own rules need.
        let as_today = |declared: &DeclaredRecord| {
            let is_same = |one: &&DeclaredRecord| one.name == declared.name;
            let levels = below.declared.iter().find(is_same);
            let levels = levels.filter(|_| !standing.iter().any(|one| is_same(&one)));
            levels.map_or_else(|| declared.clone(), |today| today.merged_as(declared))
        };
        let declared = self.declared.iter().map(as_today).collect();

        let below = &*below;
        let part = |part: &SceneRecord| {
            let (held, mut said) = part_as_read(part, &below.declared)?;
            let (held, dropped) = read_as(held, &below.declared);
            said.extend(dropped);
            Ok::<_, LoadFailure>((held, said))
        };
        let (drawn, of_drawn) = part(&self.drawn)?;
        let (added, of_added) = part(&self.added)?;
        // They back up values the columns hold: what reading them adapts is said there.
        let (witnesses, _) = part(&self.witnesses)?;
        report.extend(of_drawn);
        report.extend(of_added);
        let sheet = Sheet {
            traits,
            drawn,
            added,
            removed: self.removed.iter().map(removed_today).collect(),
            erased: self.erased.clone(),
            orders: self.orders.clone(),
            witnesses,
            declared,
            redeclared: self.redeclared.clone(),
        };
        Ok((sheet, report))
    }

    /// Returns `column` under today's names, `None` when nothing of it has a place today.
    fn named_today(
        &self,
        column: &TraitColumn,
        below: &SceneRecord,
        level: &Level<'_>,
        report: &mut Vec<ReportEntry>,
    ) -> Result<Option<TraitColumn>, LoadFailure> {
        let written = &column.component;
        let is_declared = |declared: &DeclaredRecord| declared.name == *written;
        let registration = registration_named(written);
        let name = match registration {
            Some(known) => known.type_name,
            None if below.declared.iter().chain(&self.declared).any(is_declared) => written,
            None if is_retired(written) => {
                report.extend(said(
                    column,
                    written,
                    &LeafPath::default(),
                    ReportKind::Retired,
                ));
                return Ok(None);
            }
            None => return Err(unknown(column)),
        };
        if name != written {
            let kind = ReportKind::Renamed {
                from: written.clone(),
            };
            report.extend(said(column, name, &LeafPath::default(), kind));
        }

        if registration.is_none() {
            return Ok(Some(column.clone()));
        }

        // A name is the type's, not the row's: the first row that tells is enough. One
        // whose component is of another variant does not.
        let place = column.rows.iter().find_map(|id| {
            let below = component(level.get(id)?, name)?;
            today_of(registration, &column.path, below)
        });
        let path = match place {
            None => column.path.clone(),
            Some(Today::Gone(path)) => {
                report.extend(said(column, name, &path, ReportKind::Dropped));
                return Ok(None);
            }
            Some(Today::At { path, renamed }) => {
                for (path, from) in renamed {
                    report.extend(said(column, name, &path, ReportKind::Renamed { from }));
                }
                path
            }
        };
        Ok(Some(TraitColumn {
            component: name.to_owned(),
            path,
            ..column.clone()
        }))
    }
}

/// Returns one entry for each row of `column`, on `component` at `path`.
fn said(
    column: &TraitColumn,
    component: &str,
    path: &LeafPath,
    kind: ReportKind,
) -> Vec<ReportEntry> {
    let entry = |id: &PersistentId| ReportEntry {
        path: path.to_string(),
        ..about(*id, Some(component), kind.clone())
    };
    column.rows.iter().map(entry).collect()
}

pub(in crate::scene) fn unknown(column: &TraitColumn) -> LoadFailure {
    let named = column.rows.first().map_or_else(
        || "a sheet".to_owned(),
        |id| format!("entity {:#x}", id.to_bits()),
    );
    LoadFailure::new(format!(
        "{named}: unknown component type `{}`",
        column.component
    ))
}

/// Reads the values of `columns`, already under today's names, as today's types.
///
/// A row whose value its field refuses, or is of a variant that is gone, is taken
/// out: the level's stays.
fn read_values(
    columns: &mut [TraitColumn],
    level: &Level<'_>,
    below: &SceneRecord,
    report: &mut Vec<ReportEntry>,
) -> Result<(), LoadFailure> {
    let read = |columns: &[TraitColumn], held: fn(&TraitColumn) -> &[Record]| {
        let looped = closing_loops(columns, held);
        let whole = mended(columns, level, held, |row| !looped.contains(row));
        let mut gone = HashSet::new();
        let (read, mut said) = part_as_read(&whole, &below.declared).or_else(|failure| {
            gone = of_no_variant(columns, level, held);
            if gone.is_empty() {
                return Err(failure);
            }
            let is_kept = |row: &Row| !looped.contains(row) && !gone.contains(row);
            let whole = mended(columns, level, held, is_kept);
            part_as_read(&whole, &below.declared)
        })?;
        let mut pages = read.pages;
        if !looped.is_empty() {
            // Read apart from the moves they close a loop with, which are undone once laid.
            let apart = mended(columns, level, held, |row| looped.contains(row));
            let (read, of_apart) = part_as_read(&apart, &below.declared)?;
            pages.extend(read.pages);
            said.extend(of_apart);
        }
        let mut values: HashMap<Owner, Record> = HashMap::new();
        for page in pages {
            for (name, column) in page.components.iter().zip(page.columns) {
                let owners = page.rows.iter().map(|id| (*id, name.clone()));
                values.extend(owners.zip(column.into_iter().map(SharedRecord::into_record)));
            }
        }
        Ok::<_, LoadFailure>((values, said, gone))
    };
    let (mut values, said, gone) = read(columns, |column| &column.values)?;
    let (mut was, _, _) = read(columns, |column| &column.was)?;
    let mut by_owner: HashMap<Owner, Vec<ReportEntry>> = HashMap::new();
    for entry in said {
        if let (Some(entity), Some(component)) = (entry.entity, entry.component.clone()) {
            by_owner.entry((entity, component)).or_default().push(entry);
        }
    }

    for (at, column) in columns.iter_mut().enumerate() {
        let path = column.path.to_string();
        let mut kept = TraitColumn {
            component: column.component.clone(),
            path: column.path.clone(),
            ..TraitColumn::default()
        };
        let rows = column.rows.iter().zip(&column.below).zip(&column.values);
        for (row, ((id, digest), written)) in rows.enumerate() {
            if gone.contains(&(at, *id)) {
                report.push(ReportEntry {
                    path: path.clone(),
                    ..about(*id, Some(&column.component), ReportKind::Dropped)
                });
                continue;
            }
            let owner = (*id, column.component.clone());
            // Of the whole component, only what is said of this value is the sheet's.
            let said = by_owner.get(&owner).into_iter().flatten();
            let said: Vec<&ReportEntry> = said.filter(|entry| is_in(&entry.path, &path)).collect();
            report.extend(said.iter().map(|entry| (*entry).clone()));
            let refused =
                |entry: &&&ReportEntry| entry.kind == ReportKind::Dropped && entry.path == path;
            if said.iter().any(|entry| refused(&entry)) {
                continue;
            }
            let today = |values: &mut HashMap<Owner, Record>, written: &Record| {
                let read = values.get_mut(&owner);
                let read = read.and_then(|component| leaf_mut(component, &column.path));
                read.map_or_else(|| written.clone(), |leaf| leaf.clone())
            };
            kept.rows.push(*id);
            kept.values.push(today(&mut values, written));
            let Some(written) = column.was.get(row) else {
                kept.below.push(*digest);
                continue;
            };
            // Known in full, it is compared in the form the level's now has.
            let former = today(&mut was, written);
            kept.below.push(Digest::of(&former));
            kept.was.push(former);
        }
        *column = kept;
    }
    Ok(())
}

/// Returns the rows that hang an entity where the others already hang it from itself.
///
/// One of each loop. No world gave such a sheet: a merge of two did.
fn closing_loops(columns: &[TraitColumn], held: fn(&TraitColumn) -> &[Record]) -> HashSet<Row> {
    let mut parents = HashMap::new();
    let mut rows = HashMap::new();
    for (at, column) in columns.iter().enumerate() {
        if column.component != PARENT {
            continue;
        }
        for (id, parent) in column.rows.iter().zip(held(column)) {
            parents.extend(named_by(parent).map(|parent| (*id, parent)));
            rows.insert(*id, (at, *id));
        }
    }
    let mut entities: Vec<PersistentId> = parents.keys().copied().collect();
    entities.sort();
    let moved = parents.keys().copied().collect();
    let closing = undo_loops(&entities, &mut parents, moved, |_| None);
    closing
        .iter()
        .filter_map(|id| rows.get(id).copied())
        .collect()
}

/// Returns the rows whose value, of those `held` gives, is of a variant its enum does not have.
///
/// Each is read alone in the level's component: only asked once reading them together failed.
fn of_no_variant(
    columns: &[TraitColumn],
    level: &Level<'_>,
    held: fn(&TraitColumn) -> &[Record],
) -> HashSet<Row> {
    let mut gone = HashSet::new();
    for (at, column) in columns.iter().enumerate() {
        let Some(registration) = registration_named(&column.component) else {
            continue;
        };
        for (id, value) in column.rows.iter().zip(held(column)) {
            let below = level.get(id);
            let below = below.and_then(|held| component(held, &column.component));
            let Some(mut whole) = below.cloned() else {
                continue;
            };
            if let Some(leaf) = leaf_mut(&mut whole, &column.path) {
                *leaf = value.clone();
            }
            let read = (registration.stage)(&whole, &mut AsTheyAre);
            if read.is_err_and(|error| error.is_of_no_variant()) {
                gone.insert((at, *id));
            }
        }
    }
    gone
}

/// Returns the level's components `columns` have a place in, holding what `held` gives of
/// each column there, for the rows `is_kept` says.
fn mended(
    columns: &[TraitColumn],
    level: &Level<'_>,
    held: fn(&TraitColumn) -> &[Record],
    is_kept: impl Fn(&Row) -> bool,
) -> SceneRecord {
    let mut entities: Vec<PersistentId> = Vec::new();
    let mut components: HashMap<PersistentId, OwnedComponents> = HashMap::new();
    for (at, column) in columns.iter().enumerate() {
        for (id, value) in column.rows.iter().zip(held(column)) {
            if !is_kept(&(at, *id)) {
                continue;
            }
            let name = column.component.as_str();
            let Some(below) = level.get(id).and_then(|held| component(held, name)) else {
                continue;
            };
            let mended = components.entry(*id).or_insert_with(|| {
                entities.push(*id);
                Vec::new()
            });
            let at = mended.iter().position(|(known, _)| known == name);
            let at = at.unwrap_or_else(|| {
                mended.push((name.to_owned(), below.clone()));
                mended.len() - 1
            });
            if let Some(leaf) = leaf_mut(&mut mended[at].1, &column.path) {
                *leaf = value.clone();
            }
        }
    }
    let mut pages = Pages::default();
    for id in &entities {
        pages.push(*id, components.remove(id).unwrap_or_default());
    }
    SceneRecord {
        entities,
        pages: pages.pages,
        imprints: Vec::new(),
        declared: Vec::new(),
    }
}

/// Returns `part`, whole components, as this build reads it, and what that adapted.
fn part_as_read(
    part: &SceneRecord,
    declared: &[DeclaredRecord],
) -> Result<(SceneRecord, Vec<ReportEntry>), LoadFailure> {
    if part.pages.is_empty() {
        return Ok((part.clone(), Vec::new()));
    }
    // Only added to: an entity a damaged file lists twice is still refused.
    let (read, report) = as_held(part, with_named(part), Kept::Game, declared)?;
    let read = SceneRecord {
        entities: part.entities.clone(),
        ..read
    };
    Ok((read, report.entries))
}

/// Returns whether the place `inner` names is `outer`, or inside it.
fn is_in(inner: &str, outer: &str) -> bool {
    outer.is_empty()
        || inner
            .strip_prefix(outer)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '[']))
}

/// Returns `removed` with the components' names of today.
fn removed_today(removed: &RemovedComponents) -> RemovedComponents {
    let today = |name: &String| {
        registration_named(name).map_or_else(|| name.clone(), |known| known.type_name.to_owned())
    };
    RemovedComponents {
        entity: removed.entity,
        components: removed.components.iter().map(today).collect(),
    }
}
