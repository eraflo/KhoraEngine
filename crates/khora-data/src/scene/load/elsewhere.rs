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

//! The entities outside a zone that its values name, by who they are.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use crate::ecs::{EntityDirectory, Sleepers};

/// A name read or written, and the entity it was then.
pub(super) type Named = (PersistentId, Option<EntityId>);

/// Whom a sheet names outside itself: what it calls each, with the identity it had then.
///
/// A traveller is called by its name; one called otherwise since is found all the same.
pub(in crate::scene) type SheetNames = Arc<BTreeMap<PersistentId, PersistentId>>;

/// The entities outside a zone, or outside a game's own part, as its values name them, and
/// those they named.
pub(in crate::scene) struct Elsewhere<'d> {
    directory: &'d EntityDirectory,
    /// The zone's own, asleep.
    own: Option<&'d Sleepers>,
    /// Those of the zone that sleep on once it is read, under the ids they will have.
    waiting: BTreeMap<PersistentId, EntityId>,
    names: SheetNames,
    named: RefCell<BTreeMap<PersistentId, Option<EntityId>>>,
}

impl<'d> Elsewhere<'d> {
    /// Creates what is outside the zone whose own entities are `own` and whose sheet names
    /// `names`, naming no one yet.
    pub(in crate::scene) fn of(
        directory: &'d EntityDirectory,
        own: Option<&'d Sleepers>,
        names: SheetNames,
    ) -> Self {
        Self {
            directory,
            own,
            waiting: BTreeMap::new(),
            names,
            named: RefCell::default(),
        }
    }

    /// Returns it with `people`, of the zone, told to sleep on under the ids beside them.
    pub(in crate::scene) fn with_waiting(mut self, people: &[(EntityId, PersistentId)]) -> Self {
        let people = people.iter().map(|(entity, id)| (*id, *entity));
        self.waiting = people.collect();
        self
    }

    /// Returns whether an entity answers to `id`.
    pub(in crate::scene) fn knows(&self, id: PersistentId) -> bool {
        self.directory.entity(id).is_some()
    }

    /// Returns whether an entity that is not asleep answers to `id`.
    pub(in crate::scene) fn has_awake(&self, id: PersistentId) -> bool {
        self.directory.has_awake(id)
    }

    /// Returns what `entity` is known by, noted as named.
    pub(in crate::scene) fn id_of(&self, entity: EntityId) -> Option<PersistentId> {
        let id = self.directory.id_of(entity)?;
        self.named.borrow_mut().insert(id, Some(entity));
        Some(id)
    }

    /// Returns the entity known by `id`, noted as named; none for one of the zone itself, which
    /// is gone with it.
    pub(super) fn entity(&self, id: PersistentId) -> Option<EntityId> {
        let the_one = self.names.get(&id).copied();
        // Not noted: the world may not know it yet, and the load alone says it.
        let waiting = the_one.and_then(|one| self.waiting.get(&one));
        if let Some(waiting) = waiting.or_else(|| self.waiting.get(&id)) {
            return Some(*waiting);
        }
        let mut note = |id| {
            let entity = self.directory.entity(id);
            self.named.borrow_mut().insert(id, entity);
            entity
        };
        // The very one named first; another of its name when it is gone.
        let the_one = the_one.and_then(&mut note);
        let entity = the_one.or_else(|| note(id));
        entity.filter(|entity| !self.is_own(*entity))
    }

    /// Returns those of `ids` that sleep, in the zone or waiting elsewhere, each with the id it
    /// sleeps under.
    pub(in crate::scene) fn asleep<'i>(
        &'i self,
        ids: &'i [PersistentId],
    ) -> impl Iterator<Item = (PersistentId, EntityId)> + 'i {
        let found = ids
            .iter()
            .map(|id| Some((*id, self.directory.entity(*id)?)));
        found
            .flatten()
            .filter(|(_, entity)| self.directory.is_asleep(*entity))
    }

    /// Returns every entity named, by who it is.
    pub(in crate::scene) fn into_named(self) -> Vec<Named> {
        self.named.into_inner().into_iter().collect()
    }

    /// Returns every entity named, by what it is called, with its identity.
    pub(in crate::scene) fn into_names(self) -> SheetNames {
        let directory = self.directory;
        let named = self.named.into_inner().into_iter();
        let names = named.filter_map(|(id, entity)| Some((id, directory.identity_of(entity?)?)));
        Arc::new(names.collect())
    }

    fn is_own(&self, entity: EntityId) -> bool {
        // One of its own that came elsewhere since is there, awake.
        self.own.is_some_and(|own| own.hold(entity)) && self.directory.is_asleep(entity)
    }
}
