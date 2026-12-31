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

//! Bringing a scene record into a world, all of it or none, a page at a time.
//!
//! See the book: concepts/serialization.md, "Atomic loading".

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use khora_core::ecs::ReservationHold;

use super::component_registration::{registration_named, Kept, StagedComponent};
use super::declared::{plan, DeclaredLoad};
use super::lands::Lands;
use super::load_catalog::LoadCatalog;
pub use super::load_failure::LoadFailure;
use super::loaded::Loaded;
use super::page_plan::{check_plans, PagePlan};
pub use super::prepared::Prepared;
pub(super) use super::prepared::{Rows, Source, StagedCell, StagedRow};
use super::record::{LoadReport, RecordError, ReferenceReader, ReportEntry, ReportKind};
use super::resolver::Resolver;
use super::retired::is_retired;
use super::scene_record::SceneRecord;
use super::session_only_read::SessionOnlyRead;
use super::staged_value::StagedValue;
use super::ties::Ties;
use crate::ecs::{children_of, Children, ComponentKey, Parent, RuntimeComponentDecl, World};

/// Which identities the entities brought in take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Identity {
    /// The ones the record holds, a taken one replaced by a fresh identity of
    /// its kind: a scene being opened.
    Keep,
    /// New authored ones: an imprint, a duplicate.
    Fresh,
}

/// What a successful load brought in.
#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    /// Each recorded entity, and the entity it became.
    pub entities: Vec<(PersistentId, EntityId)>,
    /// What the load adapted.
    pub report: LoadReport,
}

/// Brings `record` into `world`, atomically: on failure the world is left
/// exactly as it was.
///
/// # Errors
///
/// As [`prepare`].
pub fn apply(
    world: &mut World,
    record: &SceneRecord,
    identity: Identity,
) -> Result<Applied, LoadFailure> {
    Ok(prepare_in_place(world, record, Kept::Scene)?.commit(world, identity))
}

/// Plans every component the record declares, refusing one named like a
/// Rust component — whether a page holds it or not.
pub(super) fn plan_declared(
    world: &LoadCatalog,
    record: &SceneRecord,
    report: &LoadReport,
) -> Result<HashMap<String, Arc<DeclaredLoad>>, LoadFailure> {
    let mut loads = HashMap::with_capacity(record.declared.len());
    for declared in &record.declared {
        let load = plan(world, declared).map_err(|message| failure(message, report.clone()))?;
        if loads
            .insert(declared.name.clone(), Arc::new(load))
            .is_some()
        {
            return Err(failure(
                format!("the file declares `{}` twice", declared.name),
                report.clone(),
            ));
        }
    }
    Ok(loads)
}

/// Returns the declarations among `loads` the world does not have yet, of
/// the components `used` names: a declaration no page holds registers nothing.
pub(super) fn to_register<'n>(
    loads: &HashMap<String, Arc<DeclaredLoad>>,
    used: impl IntoIterator<Item = &'n str>,
) -> Vec<RuntimeComponentDecl> {
    let used: HashSet<&str> = used.into_iter().collect();
    let mut register: Vec<RuntimeComponentDecl> = loads
        .iter()
        .filter(|(name, _)| used.contains(name.as_str()))
        .filter_map(|(_, load)| load.register.clone())
        .collect();
    register.sort_by(|a, b| a.name.cmp(&b.name));
    register
}

/// Reads and checks `record` against `world`'s registrations, reserving an id
/// for each of its entities, without adding anything.
///
/// # Errors
///
/// When the record still links to stamps (expand it first), a component name
/// is unknown, a file declaration is refused (named like a Rust component,
/// declared twice, or unreadable), the pages do not fit together, a value cannot
/// be read, or the hierarchy has a cycle. The failure carries the report so far.
pub fn prepare(
    world: &mut World,
    record: impl Into<Arc<SceneRecord>>,
) -> Result<Prepared, LoadFailure> {
    prepare_shared(world, record.into(), Kept::Scene)
}

/// Returns what a load reads of `world`, and a hold for the `wanted` ids it reserves.
///
/// The ids are made ready from slots despawns freed, so loads in a row with no
/// frame between them reuse the store rather than grow it.
pub(super) fn readings(world: &mut World, wanted: usize) -> (Arc<LoadCatalog>, ReservationHold) {
    world.ready_reservations(wanted);
    (world.load_catalog(), world.hold_reservations())
}

/// Prepares a load as [`prepare`] does, without the world: it reads `catalog`.
///
/// `hold` holds the ids it reserves.
///
/// Runs on any thread; only [`commit`](Prepared::commit) needs the world. The
/// ids stay held until the load is committed, abandoned or dropped.
///
/// # Errors
///
/// As [`prepare`].
pub fn prepare_with(
    catalog: &LoadCatalog,
    hold: ReservationHold,
    record: impl Into<Arc<SceneRecord>>,
) -> Result<Prepared, LoadFailure> {
    Ok(prepare_kept_with(catalog, hold, record.into(), Kept::Scene)?.built(catalog))
}

/// Prepares a load as [`prepare`] does, landing the entity known as `given.0` at `given.1`.
///
/// `given.1` is an id reserved before the load, which the load neither reserves nor gives
/// back. Like [`prepare_in_place`], it keeps no source: it is committed before the borrow
/// of `world` ends.
pub(crate) fn prepare_at(
    world: &mut World,
    record: &SceneRecord,
    given: (PersistentId, EntityId),
) -> Result<Prepared, LoadFailure> {
    let (catalog, hold) = readings(world, record.entities.len());
    let ties = Ties {
        given: HashMap::from([given]),
        elsewhere: None,
    };
    let refused = SessionOnlyRead::Refused;
    prepare_given(&catalog, hold, record, Kept::Scene, ties, refused)
}

/// Prepares a load as [`prepare`] does, keeping only the components `kept` keeps.
///
/// Any other component the record holds is skipped and reported. The load
/// shares `record`, to be prepared again from it should the world's
/// components change before it commits.
pub(super) fn prepare_shared(
    world: &mut World,
    record: Arc<SceneRecord>,
    kept: Kept,
) -> Result<Prepared, LoadFailure> {
    let (catalog, hold) = readings(world, record.entities.len());
    prepare_kept_with(&catalog, hold, record, kept)
}

/// Prepares a load as [`prepare_shared`] does, without the world.
pub(super) fn prepare_kept_with(
    catalog: &LoadCatalog,
    hold: ReservationHold,
    record: Arc<SceneRecord>,
    kept: Kept,
) -> Result<Prepared, LoadFailure> {
    let (ties, refused) = (Ties::default(), SessionOnlyRead::Refused);
    let mut prepared = prepare_given(catalog, hold, &record, kept, ties, refused)?;
    prepared.set_source(Source::Record(record, kept));
    Ok(prepared)
}

/// Prepares a load as [`prepare_shared`] does, keeping no source: for a load
/// committed before the borrow of `world` ends, which nothing can make stale.
pub(super) fn prepare_in_place(
    world: &mut World,
    record: &SceneRecord,
    kept: Kept,
) -> Result<Prepared, LoadFailure> {
    let (catalog, hold) = readings(world, record.entities.len());
    let (ties, refused) = (Ties::default(), SessionOnlyRead::Refused);
    prepare_given(&catalog, hold, record, kept, ties, refused)
}

/// Prepares a load of `record`, tied as `ties` says, a value only a session holds read as
/// `session_only` says.
pub(super) fn prepare_given(
    world: &LoadCatalog,
    hold: ReservationHold,
    record: &SceneRecord,
    kept: Kept,
    ties: Ties<'_>,
    session_only: SessionOnlyRead,
) -> Result<Prepared, LoadFailure> {
    let mut report = LoadReport::default();

    // A record still linking to stamps is not a world yet: its imprints'
    // entities are in the stamps. Expanding it is the caller's to do.
    if !record.imprints.is_empty() {
        return Err(failure(
            "the record links to stamps — expand it before loading".to_owned(),
            report,
        ));
    }

    // The components the file describes itself, read before any page names
    // one: what they are decides how their columns are read.
    let declared = plan_declared(world, record, &report)?;

    // Names first: nothing is reserved for a file that names a type nobody
    // has, or whose pages do not fit together.
    let mut plans = Vec::with_capacity(record.pages.len());
    for page in &record.pages {
        if page.columns.len() != page.components.len() {
            return Err(failure(
                format!(
                    "a page lists {} components but holds {} columns",
                    page.components.len(),
                    page.columns.len()
                ),
                report,
            ));
        }
        let mut columns = Vec::with_capacity(page.components.len());
        for (index, (name, column)) in page.components.iter().zip(&page.columns).enumerate() {
            if column.len() != page.rows.len() {
                return Err(failure(
                    format!(
                        "the `{name}` column holds {} values for {} rows",
                        column.len(),
                        page.rows.len()
                    ),
                    report,
                ));
            }
            match registration_named(name) {
                // Derived or runtime state is rebuilt, never read: a recorded
                // copy could only disagree with its source. Skipped, reported.
                Some(reg) if !kept.keeps(reg) => {
                    for id in &page.rows {
                        report.entries.push(ReportEntry {
                            entity: Some(*id),
                            component: Some(reg.type_name.to_owned()),
                            path: String::new(),
                            kind: ReportKind::NotSaved,
                        });
                    }
                }
                Some(reg) => {
                    if reg.type_name != name {
                        for id in &page.rows {
                            report.entries.push(ReportEntry {
                                entity: Some(*id),
                                component: Some(reg.type_name.to_owned()),
                                path: String::new(),
                                kind: ReportKind::Renamed { from: name.clone() },
                            });
                        }
                    }
                    columns.push((index, Loaded::Rust(reg)));
                }
                // Runtime state a scene does not keep — a behavior's state
                // companion — is skipped, said so; its declaration was read.
                None if declared
                    .get(name.as_str())
                    .is_some_and(|load| load.resumable && kept == Kept::Scene) =>
                {
                    for id in &page.rows {
                        report.entries.push(ReportEntry {
                            entity: Some(*id),
                            component: Some(name.clone()),
                            path: String::new(),
                            kind: ReportKind::NotSaved,
                        });
                    }
                }
                None if declared.contains_key(name) => {
                    columns.push((index, Loaded::Declared(Arc::clone(&declared[name]))));
                }
                None if is_retired(name) => {
                    for id in &page.rows {
                        report.entries.push(ReportEntry {
                            entity: Some(*id),
                            component: Some(name.clone()),
                            path: String::new(),
                            kind: ReportKind::Retired,
                        });
                    }
                }
                // A name nothing registers, declares or retires fails the whole load.
                None => {
                    let named = page.rows.first().map_or_else(
                        || "a page".to_owned(),
                        |id| format!("entity {:#x}", id.to_bits()),
                    );
                    return Err(failure(
                        format!("{named}: unknown component type `{name}`"),
                        report,
                    ));
                }
            }
        }
        plans.push(PagePlan {
            rows: &page.rows,
            columns,
        });
    }

    let mut prepared = prepare_pages(
        world,
        hold,
        &record.entities,
        ties,
        plans,
        report,
        session_only,
        |loaded, page, column, row, references| {
            let value = &record.pages[page].columns[column][row];
            match loaded {
                Loaded::Rust(reg) => (reg.stage)(value, references),
                Loaded::Declared(load) => load.stage_record(value, references),
            }
        },
    )?;
    // A component the load skipped registers nothing.
    let used = record
        .pages
        .iter()
        .flat_map(|page| page.components.iter().map(String::as_str))
        .filter(|name| {
            !declared
                .get(*name)
                .is_some_and(|load| load.resumable && kept == Kept::Scene)
        });
    prepared.set_register(to_register(&declared, used));
    Ok(prepared)
}

/// Prepares a load whose names are resolved, whatever its values are held as.
///
/// `stage` reads one value, given its component, page, file column and row.
/// A value only a session holds is kept or refused as `session_only` says; its
/// entity is loaded without one refused. On any failure, nothing stays reserved.
#[expect(
    clippy::too_many_arguments,
    reason = "a record load and a snapshot load differ in these inputs and in how they stage"
)]
pub(super) fn prepare_pages(
    world: &LoadCatalog,
    hold: ReservationHold,
    entities: &[PersistentId],
    ties: Ties<'_>,
    plans: Vec<PagePlan<'_>>,
    mut report: LoadReport,
    session_only: SessionOnlyRead,
    mut stage: impl FnMut(
        &Loaded,
        usize,
        usize,
        usize,
        &mut dyn ReferenceReader,
    ) -> Result<StagedComponent, RecordError>,
) -> Result<Prepared, LoadFailure> {
    if let Err(message) = check_plans(world, entities, &plans) {
        return Err(failure(message, report));
    }

    let reserved: HashMap<PersistentId, EntityId> = entities
        .iter()
        .map(|id| {
            let given = ties.given.get(id).copied();
            (*id, given.unwrap_or_else(|| hold.reserve()))
        })
        .collect();
    let mut references = Resolver {
        nowhere: world.nowhere(),
        reserved: &reserved,
        elsewhere: ties.elsewhere,
        current: None,
        bound: None,
        entries: Vec::new(),
        session_only: false,
    };

    let parent_key = ComponentKey::of::<Parent>();
    let mut staged: Vec<StagedCell> = Vec::new();
    let mut parents: HashMap<EntityId, EntityId> = HashMap::new();
    let mut error = None;
    'read: for (page, plan) in plans.iter().enumerate() {
        for (row, id) in plan.rows.iter().enumerate() {
            for (column, loaded) in &plan.columns {
                references.current = Some((*id, loaded.clone()));
                references.bound = None;
                references.session_only = false;
                match stage(loaded, page, *column, row, &mut references) {
                    Ok(_) if session_only.refuses(references.session_only) => {
                        report.entries.push(ReportEntry {
                            entity: Some(*id),
                            component: Some(loaded.name().to_owned()),
                            path: String::new(),
                            kind: ReportKind::Dropped,
                        });
                    }
                    Ok(read) => {
                        // A `Parent` is kept when the load brings the entity it was
                        // read as, the one the resolver bound.
                        let parent = references.bound.filter(|_| loaded.key() == parent_key);
                        if let Some(parent) = parent {
                            parents.insert(reserved[id], parent);
                        }
                        if loaded.key() != parent_key || parent.is_some() {
                            staged.push((reserved[id], loaded.key(), read.component));
                        }
                        report
                            .entries
                            .extend(read.report.into_iter().map(|entry| ReportEntry {
                                entity: Some(*id),
                                component: Some(loaded.name().to_owned()),
                                ..entry
                            }));
                    }
                    Err(failed) => {
                        error = Some(format!(
                            "entity {:#x}, component `{}`: {failed}",
                            id.to_bits(),
                            loaded.name()
                        ));
                        break 'read;
                    }
                }
            }
        }
    }
    report.entries.append(&mut references.entries);

    let children = match error {
        Some(_) => None,
        None => match children_of(&parents, entities.iter().map(|id| reserved[id])) {
            Ok(children) => Some(children),
            Err(entity) => {
                let id = reserved
                    .iter()
                    .find(|(_, reserved)| **reserved == entity)
                    .map_or(0, |(id, _)| id.to_bits());
                error = Some(format!("entity {id:#x} is its own ancestor"));
                None
            }
        },
    };
    let (None, Some(mut children)) = (&error, children) else {
        // The hold, dropped here, gives every id it reserved back.
        let message = error.unwrap_or_default();
        return Err(failure(message, report));
    };
    let entities: Vec<_> = entities.iter().map(|id| (*id, reserved[id])).collect();
    // `Parent` is recorded; `Children` is derived from it.
    for (_, entity) in &entities {
        if let Some(children) = children.remove(entity) {
            let key = ComponentKey::of::<Children>();
            staged.push((*entity, key, Box::new(StagedValue(children))));
        }
    }
    Ok(Prepared {
        entities,
        given: ties.given.into_values().collect(),
        named: Vec::new(),
        wakes: None,
        rows: Rows::Staged(staged),
        register: Vec::new(),
        report,
        hold,
        generation: world.generation(),
        source: None,
        stamps: Vec::new(),
        away: Vec::new(),
        newcomers: Vec::new(),
        waiting: Vec::new(),
        woken: Vec::new(),
        lands: Lands::Whole,
    })
}

pub(super) fn failure(message: String, report: LoadReport) -> LoadFailure {
    LoadFailure {
        report,
        ..LoadFailure::new(message)
    }
}
