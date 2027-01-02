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

//! A side of a merge as this build reads it, the sheets of its imprints included.

use std::collections::{HashMap, HashSet};

use khora_core::ecs::PersistentId;

use super::declarations::all_of;
use crate::scene::component_registration::{registration_named, Kept};
use crate::scene::declared::{described, DeclaredRecord};
use crate::scene::declared_cells::{fitted, layout_of, value_written};
use crate::scene::entity_refs::referenced;
use crate::scene::load::load_failure::LoadFailure;
use crate::scene::load::pages::{components_of, owned, Components, Pages};
use crate::scene::record::{Record, ReportEntry};
use crate::scene::retired::is_retired;
use crate::scene::save::as_read;
use crate::scene::scene_record::{ImprintRecord, PageRecord, SceneRecord};
use crate::scene::sheet::{path_today, unknown, LeafPath, LeafStep, Sheet, TraitColumn};

/// Returns `record` by today's names and types, its declared components under `declared`,
/// and what reading it adapted.
///
/// A path a sheet moves a value at, inside a variant that is not its component's default,
/// stays as written: only its stamp tells today's.
///
/// # Errors
/// The record does not read in this build.
pub(super) fn read(
    record: &SceneRecord,
    declared: &[DeclaredRecord],
) -> Result<(SceneRecord, Vec<ReportEntry>), LoadFailure> {
    let own = all_of(record);
    let sheets = || record.imprints.iter().map(|imprint| &imprint.sheet);
    // Read together: a member has one row among what its sheet gives and makes.
    let given = sheets().flat_map(|sheet| [&sheet.added, &sheet.drawn]);
    let pages = given.flat_map(|part| &part.pages).chain(&record.pages);
    let (scene, said) = read_pages(&record.entities, pages.cloned().collect(), &own, declared)?;
    let witnesses = sheets().flat_map(|sheet| &sheet.witnesses.pages);
    // They back up values the traits hold.
    let (witnesses, _) = read_pages(&[], witnesses.cloned().collect(), &own, declared)?;

    let (held, seen) = (components_of(&scene), components_of(&witnesses));
    let mut places = HashMap::new();
    let imprints = record.imprints.iter().map(|imprint| {
        let sheet = &imprint.sheet;
        let mut read = Sheet {
            added: part(&sheet.added.entities, &held, declared),
            drawn: part(&sheet.drawn.entities, &held, declared),
            witnesses: part(&sheet.witnesses.entities, &seen, declared),
            ..sheet.clone()
        };
        name_as_today(&mut read, declared, &mut places)?;
        for column in &mut read.traits {
            type_as_today(column, declared);
        }
        Ok(ImprintRecord {
            sheet: read,
            ..imprint.clone()
        })
    });
    let links: HashSet<PersistentId> = record.imprints.iter().map(|one| one.root).collect();
    let imprints = imprints.collect::<Result<_, LoadFailure>>()?;
    let mut pages = Pages::default();
    for id in record.entities.iter().filter(|id| !links.contains(id)) {
        pages.push(*id, held.get(id).map(owned).unwrap_or_default());
    }
    let read = SceneRecord {
        entities: record.entities.clone(),
        declared: described(&pages.pages, declared),
        pages: pages.pages,
        imprints,
    };
    Ok((read, said))
}

/// Returns `pages` as this build reads them, `entities` listed with whatever they name,
/// and what reading them adapted.
fn read_pages(
    entities: &[PersistentId],
    pages: Vec<PageRecord>,
    own: &[DeclaredRecord],
    declared: &[DeclaredRecord],
) -> Result<(SceneRecord, Vec<ReportEntry>), LoadFailure> {
    let record = SceneRecord {
        entities: Vec::new(),
        declared: described(&pages, own),
        pages,
        imprints: Vec::new(),
    };
    let mut listed = HashSet::new();
    let rows = record
        .pages
        .iter()
        .flat_map(|page| page.rows.iter().copied());
    let among = entities
        .iter()
        .copied()
        .chain(rows)
        .chain(referenced(&record));
    let among = among.filter(|id| listed.insert(*id)).collect();
    as_read(&record, among, Kept::Scene, declared).map(|(read, report)| (read, report.entries))
}

fn part(
    entities: &[PersistentId],
    held: &HashMap<PersistentId, Components<'_>>,
    declared: &[DeclaredRecord],
) -> SceneRecord {
    let mut pages = Pages::default();
    for id in entities {
        pages.push(*id, held.get(id).map(owned).unwrap_or_default());
    }
    SceneRecord {
        entities: entities.to_vec(),
        declared: described(&pages.pages, declared),
        pages: pages.pages,
        imprints: Vec::new(),
    }
}

/// Gives each component `sheet` names, and each field it moves, its name today.
///
/// `places` are the fields already looked up.
///
/// # Errors
/// It moves a value of a component nothing declares.
fn name_as_today(
    sheet: &mut Sheet,
    declared: &[DeclaredRecord],
    places: &mut HashMap<(&'static str, LeafPath), LeafPath>,
) -> Result<(), LoadFailure> {
    for column in &mut sheet.traits {
        let name = column.component.as_str();
        match registration_named(name) {
            Some(registration) => {
                registration.type_name.clone_into(&mut column.component);
                let written = std::mem::take(&mut column.path);
                let place = places.entry((registration.type_name, written.clone()));
                let today = place.or_insert_with(|| path_today(registration, &written));
                column.path = today.clone();
            }
            None if declared.iter().any(|one| one.name == name) || is_retired(name) => {}
            None => return Err(unknown(column)),
        }
    }
    for name in sheet.removed.iter_mut().flat_map(|one| &mut one.components) {
        if let Some(registration) = registration_named(name) {
            registration.type_name.clone_into(name);
        }
    }
    Ok(())
}

/// Gives the values of `column` the form a record writer writes them in.
///
/// A text file tells neither a struct's name nor a number's width: without them a
/// value left alone would differ from itself.
fn type_as_today(column: &mut TraitColumn, declared: &[DeclaredRecord]) {
    let TraitColumn {
        component,
        path,
        values,
        was,
        ..
    } = column;
    let held = values.iter_mut().chain(was);
    if let Some(registration) = registration_named(component) {
        let typing = &(registration.traced)().typing;
        return held.for_each(|value| *value = typing.typed(path, value));
    }
    let mut declared = declared.iter();
    let declared = declared.find(|one| one.name == *component);
    let layout = declared.and_then(layout_of);
    let slot = layout.as_ref().and_then(|layout| match path.0.as_slice() {
        [LeafStep::Field(field)] => layout.slot_of(field),
        _ => None,
    });
    let written = |value: &Record| {
        let fit = layout.as_ref().zip(slot);
        // One the field refuses is left for the load to drop, and to say so.
        let fit = fit.and_then(|(layout, slot)| fitted(layout, slot, value, None));
        fit.map_or_else(|| value_written(value), |(value, _)| value)
    };
    held.for_each(|value| *value = written(value));
}
