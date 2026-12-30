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

//! Who each entity of a world is, alive or asleep with a zone left.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::Arc;

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use super::persistent_ids::PersistentIds;
use super::World;
use crate::ecs::shared::Shared;

/// Who each entity of a world was at one moment, alive or asleep: read on any thread.
///
/// The default knows no one. It shares the world's identities until the world gives one.
#[derive(Debug, Clone, Default)]
pub struct EntityDirectory {
    ids: Shared<PersistentIds>,
    travellers: Arc<TravellerNames>,
}

impl EntityDirectory {
    /// Returns a directory that knows `people` alone, each by the identity beside it.
    pub(crate) fn of(people: &[(EntityId, PersistentId)]) -> Self {
        let mut ids = PersistentIds::seeded(0);
        ids.bind_all(people);
        Self {
            ids: Shared::new(ids),
            travellers: Arc::default(),
        }
    }

    /// Returns the entity known by `id`, alive or asleep; a traveller by its `Traveller::id` too.
    pub fn entity(&self, id: PersistentId) -> Option<EntityId> {
        let holder = self.ids.holder(id);
        holder.or_else(|| self.travellers.by_name.get(&id).copied())
    }

    /// Returns what `entity`, alive or asleep, is known by: a traveller, by its name.
    pub fn id_of(&self, entity: EntityId) -> Option<PersistentId> {
        let name = self.travellers.names.get(&entity).copied();
        name.or_else(|| self.identity_of(entity))
    }

    /// Returns the identity of `entity`, alive or asleep: a traveller's own, whatever its name.
    pub(crate) fn identity_of(&self, entity: EntityId) -> Option<PersistentId> {
        self.ids.of(entity)
    }
}

/// The travellers no entity's identity hides, by name and back: the first of each name.
#[derive(Debug, Default)]
struct TravellerNames {
    by_name: HashMap<PersistentId, EntityId>,
    names: HashMap<EntityId, PersistentId>,
}

impl World {
    /// Returns who each entity of the world is, every live one given its identity first.
    pub fn directory(&mut self) -> EntityDirectory {
        self.identify_all();
        EntityDirectory {
            travellers: Arc::new(self.traveller_names()),
            ids: self.identity.get_mut().clone(),
        }
    }

    /// Returns the entity known by `id`, alive or asleep; a traveller by its `Traveller::id` too.
    pub fn known_as(&self, id: PersistentId) -> Option<EntityId> {
        let holder = self.identity.holder(id);
        holder.or_else(|| self.traveller_names().by_name.get(&id).copied())
    }

    /// Returns the entity whose identity is `id`, alive or asleep: no other may be given it.
    pub(crate) fn holder_of(&self, id: PersistentId) -> Option<EntityId> {
        self.identity.holder(id)
    }

    /// Returns whether each of `named` is known by its id as [`Self::known_as`] says.
    pub(crate) fn are_known_as(&self, named: &[(PersistentId, Option<EntityId>)]) -> bool {
        // Looked up at the first name that is no entity's identity: a world has few travellers,
        // but they are found by reading it.
        let travellers = OnceCell::new();
        named.iter().all(|(id, entity)| {
            let holder = self.identity.holder(*id);
            let traveller = || {
                let travellers = travellers.get_or_init(|| self.traveller_names());
                travellers.by_name.get(id).copied()
            };
            holder.or_else(traveller) == *entity
        })
    }

    fn traveller_names(&self) -> TravellerNames {
        let mut travellers = TravellerNames::default();
        for (entity, name) in self.travellers() {
            let is_free = self.identity.holder(name).is_none();
            if is_free && !travellers.by_name.contains_key(&name) {
                travellers.by_name.insert(name, entity);
                travellers.names.insert(entity, name);
            }
        }
        travellers
    }
}
