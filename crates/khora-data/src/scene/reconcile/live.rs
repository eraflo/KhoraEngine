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

//! The running world read and named by a record's own ids.

use std::collections::{HashMap, HashSet};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use super::super::apply::LoadFailure;
use super::super::capture::descend;
use super::super::component_registration::{
    component_to_record, registration_of, ComponentRegistration, Kept,
};
use super::super::declared::{is_saved_declared, write_value};
use super::super::record::{
    EntityRef, RecordError, ReferenceReader, ReferenceWriter, ReportEntry, ReportKind,
};
use super::super::sheet::PARENT;
use super::naming::Naming;
use super::rows::Rows;
use crate::ecs::{Parent, World};
use crate::scene::load::pages::OwnedComponents;
use crate::scene::record::SharedRecord;

/// Returns the components `touched` names of the entities of `world` it names, dead ones left out.
///
/// # Errors
/// A value cannot be written as a record.
pub(super) fn touched_rows(
    world: &World,
    naming: &Naming<'_>,
    touched: &[(PersistentId, Vec<String>)],
) -> Result<Rows, LoadFailure> {
    let mut rows = Vec::with_capacity(touched.len());
    for (id, names) in touched {
        if let Some(entity) = world.entity_with_id(naming.there(*id)) {
            rows.push((*id, components(world, naming, entity, names)?));
        }
    }
    Ok(Rows(rows))
}

/// Returns the entities `touched` names and all that hangs from them, in tree order.
///
/// Each with its `Parent` and the components `touched` names, or every one a scene
/// keeps for those in `whole`. What the author hung there counts: it moves, or loses
/// its parent, with them.
///
/// # Errors
/// As [`touched_rows`].
pub(super) fn whole_rows(
    world: &World,
    naming: &Naming<'_>,
    touched: &[(PersistentId, Vec<String>)],
    whole: &HashSet<PersistentId>,
) -> Result<Rows, LoadFailure> {
    let mut names: HashMap<EntityId, (PersistentId, &[String])> = HashMap::new();
    let mut listed = Vec::with_capacity(touched.len());
    for (id, wanted) in touched {
        if let Some(entity) = world.entity_with_id(naming.there(*id)) {
            names.insert(entity, (*id, wanted));
            listed.push(entity);
        }
    }
    let roots = listed
        .iter()
        .filter(|entity| {
            world
                .get::<Parent>(**entity)
                .is_none_or(|parent| !names.contains_key(&parent.0))
        })
        .copied()
        .collect();
    let mut seen = HashSet::new();
    let mut entities = descend(world, roots, &mut seen);
    // On a loop a damaged hierarchy made: no root reaches them.
    entities.extend(listed.into_iter().filter(|entity| seen.insert(*entity)));

    let mut rows = Vec::with_capacity(entities.len());
    for entity in entities {
        let (id, wanted) = match names.get(&entity) {
            Some((id, wanted)) => (*id, *wanted),
            None => match world.persistent_id(entity) {
                Some(id) => (naming.here(id), &[][..]),
                None => continue,
            },
        };
        let mut held = match whole.contains(&id) {
            true => components(world, naming, entity, &kept_names(world))?,
            false => components(world, naming, entity, wanted)?,
        };
        // Hung from one of these all the same, it takes its place among them.
        let is_among = || {
            let parent = world.get::<Parent>(entity);
            parent.is_some_and(|parent| seen.contains(&parent.0))
        };
        if !naming.is_placed_by_the_scene(id) || is_among() {
            held.extend(component(world, naming, entity, PARENT)?);
            held.sort_by(|(a, _), (b, _)| a.cmp(b));
        }
        rows.push((id, held));
    }
    Ok(Rows(rows))
}

/// Returns the name of every component of `world` a scene keeps.
fn kept_names(world: &World) -> Vec<String> {
    let rust = inventory::iter::<ComponentRegistration>
        .into_iter()
        .filter(|registration| Kept::Scene.keeps(registration))
        .map(|registration| registration.type_name.to_owned());
    let registry = world.components();
    let declared = registry
        .iter()
        .filter(|vtable| is_saved_declared(vtable, Kept::Scene))
        .map(|vtable| vtable.name.to_string());
    let mut names: Vec<String> = rust.chain(declared).collect();
    names.sort();
    names
}

/// Returns the components of `entity` that `names` lists and it holds, `Parent` left out.
fn components(
    world: &World,
    naming: &Naming<'_>,
    entity: EntityId,
    names: &[String],
) -> Result<OwnedComponents, LoadFailure> {
    let mut held = Vec::with_capacity(names.len());
    for name in names.iter().filter(|name| *name != PARENT) {
        held.extend(component(world, naming, entity, name)?);
    }
    Ok(held)
}

/// Returns the component `name` of `entity` as a record, `None` when it lacks it.
fn component(
    world: &World,
    naming: &Naming<'_>,
    entity: EntityId,
    name: &str,
) -> Result<Option<(String, SharedRecord)>, LoadFailure> {
    let mut references = Named { world, naming };
    let written = match registration_of(name) {
        Some(registration) => component_to_record(registration, world, entity, &mut references),
        None => {
            let registry = world.components();
            registry
                .key_named(name)
                .and_then(|key| Some((registry.vtable(key)?, world.cell(entity, key)?)))
                .map(|(vtable, (column, row))| write_value(vtable, column, row, &mut references))
        }
    };
    written
        .transpose()
        .map(|value| value.map(|value| (name.to_owned(), value.into())))
        .map_err(|error| unwritten(name, &error))
}

fn unwritten(name: &str, error: &RecordError) -> LoadFailure {
    LoadFailure::new(format!(
        "the world's `{name}` cannot be written down: {error}"
    ))
}

/// Writes an entity as the record names it, one the record lacks by its own identity.
struct Named<'w, 's> {
    world: &'w World,
    naming: &'w Naming<'s>,
}

impl ReferenceWriter for Named<'_, '_> {
    fn write_entity(&mut self, entity: EntityId) -> EntityRef {
        if self.world.nowhere_entity() == Some(entity) {
            return EntityRef::Outside;
        }
        self.world
            .identity_even_asleep(entity)
            .map_or(EntityRef::Outside, |id| EntityRef::Id(self.naming.here(id)))
    }
}

/// Reads the entities a record names as those of the world, one made meanwhile included.
pub(super) struct Resolving<'w, 's> {
    pub(super) world: &'w World,
    pub(super) naming: &'w Naming<'s>,
    /// What a reference to nothing names.
    pub(super) nowhere: EntityId,
    /// The entities being made, by the record's ids.
    pub(super) made: &'w HashMap<PersistentId, EntityId>,
    /// The entities being destroyed.
    pub(super) lost: &'w HashSet<PersistentId>,
    /// The entity and component being read, for the report.
    pub(super) current: Option<(PersistentId, String)>,
    pub(super) report: Vec<ReportEntry>,
}

impl Resolving<'_, '_> {
    /// Returns the entity the record knows as `id`, unless it goes or is not there.
    pub(super) fn entity(&self, id: PersistentId) -> Option<EntityId> {
        if self.lost.contains(&id) {
            return None;
        }
        self.made
            .get(&id)
            .copied()
            .or_else(|| self.world.entity_with_id(self.naming.there(id)))
    }
}

impl ReferenceReader for Resolving<'_, '_> {
    fn read_entity(&mut self, reference: EntityRef) -> Result<EntityId, RecordError> {
        // One written as outside was said when the record was read.
        let EntityRef::Id(id) = reference else {
            return Ok(self.nowhere);
        };
        // One asleep hangs from nothing and takes no value, but may be named.
        let asleep = || self.world.sleeper_known_as(self.naming.there(id));
        if let Some(entity) = self.entity(id).or_else(asleep) {
            return Ok(entity);
        }
        let (entity, component) = self.current.clone().unzip();
        self.report.push(ReportEntry {
            entity,
            component,
            path: String::new(),
            kind: ReportKind::DeadReference,
        });
        Ok(self.nowhere)
    }
}
