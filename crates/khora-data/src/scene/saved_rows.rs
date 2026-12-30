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

//! What a capture keeps of a world's rows, written one row at a time.

use std::any::TypeId;
use std::collections::HashMap;

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use super::capture::{SaveError, Saved, SessionValues};
use super::component_registration::{ComponentRegistration, Kept};
use super::declared::is_saved_declared;
use super::record::{EntityRef, RecordError, ReferenceWriter, ReportEntry, ReportKind};
use crate::ecs::{AnyVec, ComponentKey, Member, Parent, World};

/// The rows of a world a capture reads, each written alone.
pub(super) struct SavedRows<'w> {
    world: &'w World,
    /// What each page has to save, sorted by name, by page id.
    pages: Vec<Vec<Saved<'w>>>,
    /// The entity whose parent is left out: a subtree lands wherever it is made.
    root: Option<EntityId>,
    references: References<'w>,
}

impl<'w> SavedRows<'w> {
    /// Returns the rows of `entities`, holding what `kept` keeps, and their identities in order.
    ///
    /// # Errors
    /// One of `entities` is not alive.
    pub(super) fn of(
        world: &'w World,
        entities: &[EntityId],
        root: Option<EntityId>,
        kept: Kept,
    ) -> Result<(Self, Vec<PersistentId>), SaveError> {
        let mut inside = HashMap::with_capacity(entities.len());
        let mut ids = Vec::with_capacity(entities.len());
        for &entity in entities {
            let id = world
                .persistent_id(entity)
                .ok_or(SaveError::NoSuchEntity(entity))?;
            inside.insert(entity, id);
            ids.push(id);
        }
        let rows = Self {
            world,
            pages: saved_pages(world, kept),
            root,
            references: References {
                inside,
                outside: None,
                is_tie: false,
                session_only: false,
            },
        };
        Ok((rows, ids))
    }

    /// Has an entity not captured be written as who `outside` says it is, where a value names it.
    pub(super) fn naming(
        mut self,
        outside: impl Fn(EntityId) -> Option<PersistentId> + 'w,
    ) -> Self {
        self.references.outside = Some(Box::new(outside));
        self
    }

    /// Returns what page `page_id` has to save, sorted by name.
    pub(super) fn saved_in(&self, page_id: usize) -> &[Saved<'w>] {
        &self.pages[page_id]
    }

    /// Returns the identity of `entity`, if it is among those captured.
    pub(super) fn id_of(&self, entity: EntityId) -> Option<PersistentId> {
        self.references.inside.get(&entity).copied()
    }

    /// Writes with `write` what `entity`'s row `row` of page `page_id` has to save, into `written`.
    ///
    /// A value only this session holds is kept or left out as `session` says.
    ///
    /// # Errors
    /// A component's value cannot be written.
    pub(super) fn write_row<V>(
        &mut self,
        (page_id, row): (usize, usize),
        entity: EntityId,
        session: &mut SessionValues<'_>,
        write: &mut impl FnMut(
            Saved<'w>,
            &dyn AnyVec,
            usize,
            &mut dyn ReferenceWriter,
        ) -> Result<V, RecordError>,
        written: &mut Vec<(Saved<'w>, V)>,
    ) -> Result<(), SaveError> {
        // A save keeps the state play resumes from where there is something to
        // resume; a reading of a save already made keeps all it holds.
        let saving = matches!(session, SessionValues::LeftOut(_));
        let page = &self.world.storage.pages[page_id];
        for saved in &self.pages[page_id] {
            if Some(entity) == self.root && saved.key() == ComponentKey::of::<Parent>() {
                continue;
            }
            if saving && !saved.is_resumed_by(self.world, entity) {
                continue;
            }
            // A marker the row does not hold.
            let Some((column, value_row)) = page.cell(saved.key(), row) else {
                continue;
            };
            let references = &mut self.references;
            references.is_tie = is_tie(saved.key());
            references.session_only = false;
            let value = write(*saved, column, value_row, references).map_err(|error| {
                SaveError::Component {
                    component: saved.name().to_owned(),
                    error,
                }
            })?;
            if let (true, SessionValues::LeftOut(left_out)) =
                (self.references.session_only, &mut *session)
            {
                left_out.push(ReportEntry {
                    entity: self.id_of(entity),
                    component: Some(saved.name().to_owned()),
                    path: String::new(),
                    kind: ReportKind::NotSaved,
                });
                continue;
            }
            written.push((*saved, value));
        }
        Ok(())
    }
}

/// Returns what `kept` keeps of each page of `world`, sorted by name, by page id.
fn saved_pages(world: &World, kept: Kept) -> Vec<Vec<Saved<'_>>> {
    let registrations: HashMap<TypeId, &'static ComponentRegistration> =
        inventory::iter::<ComponentRegistration>
            .into_iter()
            .filter(|reg| kept.keeps(reg))
            .map(|reg| (reg.type_id, reg))
            .collect();
    let registry = world.components();
    let pages = world.storage.pages.iter().map(|page| {
        let keys = page.keys.iter().chain(page.markers.keys());
        let mut saved: Vec<Saved<'_>> = keys
            .filter_map(|key| match key {
                ComponentKey::Rust(type_id) => registrations.get(type_id).copied().map(Saved::Rust),
                // Described by the record, beside its pages.
                ComponentKey::Declared(_) => registry
                    .vtable(*key)
                    .filter(|vtable| is_saved_declared(vtable, kept))
                    .map(Saved::Declared),
            })
            .collect();
        saved.sort_by_key(|saved| saved.name());
        saved
    });
    pages.collect()
}

/// Returns whether component `key` ties an entity to one it is loaded with, its parent or the
/// root of its imprint: what it names outside a capture is nothing.
pub(super) fn is_tie(key: ComponentKey) -> bool {
    key == ComponentKey::of::<Parent>() || key == ComponentKey::of::<Member>()
}

/// Writes an entity the capture holds by its identity, any other as `outside` says it is.
struct References<'w> {
    inside: HashMap<EntityId, PersistentId>,
    /// Who the others are: no one without it.
    outside: Option<Box<dyn Fn(EntityId) -> Option<PersistentId> + 'w>>,
    /// Whether the value being written ties its entity to one it is loaded with.
    is_tie: bool,
    /// Whether the value last written holds what only this session holds.
    session_only: bool,
}

impl ReferenceWriter for References<'_> {
    fn write_entity(&mut self, entity: EntityId) -> EntityRef {
        let inside = self.inside.get(&entity).copied();
        let outside = self.outside.as_ref().filter(|_| !self.is_tie);
        let id = inside.or_else(|| outside?(entity));
        id.map_or(EntityRef::Outside, EntityRef::Id)
    }

    fn write_session_only(&mut self) {
        self.session_only = true;
    }
}
