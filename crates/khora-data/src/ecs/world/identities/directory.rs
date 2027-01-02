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
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ZoneId};

use super::persistent_ids::PersistentIds;
use crate::ecs::shared::Shared;
use crate::ecs::world::World;

/// Who each entity of a world was at one moment, alive or asleep: read on any thread.
///
/// The default knows no one. It shares the world's identities until the world gives one.
#[derive(Debug, Clone, Default)]
pub struct EntityDirectory {
    ids: Shared<PersistentIds>,
    travellers: Arc<TravellerNames>,
    /// Those of the game that have no id: a sheet alone has them.
    in_sheets: Arc<HashSet<PersistentId>>,
    /// Those asleep that wait for one gone elsewhere: they come with it.
    waiting: Arc<HashSet<PersistentId>>,
    /// What the sheet of each zone left, or of the game itself, did of its level's own.
    fates: Arc<HashMap<Option<ZoneId>, Fates>>,
}

impl EntityDirectory {
    /// Returns a directory that knows `people` alone, each by the identity beside it.
    pub(crate) fn of(people: &[(EntityId, PersistentId)]) -> Self {
        let mut ids = PersistentIds::seeded(0);
        ids.bind_all(people);
        Self {
            ids: Shared::new(ids),
            ..Self::default()
        }
    }

    /// Returns the directory knowing `ids` too, entities that sheets alone have.
    pub fn also_knowing(mut self, ids: impl IntoIterator<Item = PersistentId>) -> Self {
        let mut ids = ids.into_iter().peekable();
        if ids.peek().is_some() {
            Arc::make_mut(&mut self.in_sheets).extend(ids);
        }
        self
    }

    /// Returns the directory knowing that `ids` wait for one gone elsewhere.
    pub(crate) fn with_waiting(mut self, ids: impl IntoIterator<Item = PersistentId>) -> Self {
        self.waiting = Arc::new(ids.into_iter().collect());
        self
    }

    /// Returns the directory knowing what the sheets of the places beside them did.
    pub(crate) fn with_fates(
        mut self,
        fates: impl IntoIterator<Item = (Option<ZoneId>, Fates)>,
    ) -> Self {
        self.fates = Arc::new(fates.into_iter().collect());
        self
    }

    /// Returns whether `id` sleeps until the one it hangs from, gone elsewhere, is there.
    pub(crate) fn is_waiting(&self, id: PersistentId) -> bool {
        self.waiting.contains(&id)
    }

    /// Returns what the sheet of `place` did of its level's own; `None` when none is known.
    pub(crate) fn fates(&self, place: Option<ZoneId>) -> Option<&Fates> {
        self.fates.get(&place)
    }

    /// Returns whether the game has `id` alive, or on a sheet that is not its level's.
    pub(crate) fn has_awake(&self, id: PersistentId) -> bool {
        self.in_sheets.contains(&id) || self.ids.entity(id).is_some()
    }

    /// Returns whether the game has the entity `id`, one that a sheet alone has included.
    pub fn knows(&self, id: PersistentId) -> bool {
        self.in_sheets.contains(&id) || self.waiting.contains(&id) || self.entity(id).is_some()
    }

    /// Returns the entity known by `id`, alive or asleep; a traveller by its `Traveller::id` too.
    pub fn entity(&self, id: PersistentId) -> Option<EntityId> {
        let holder = self.ids.holder(id);
        holder.or_else(|| self.travellers.by_name.get(&id).copied())
    }

    /// Returns whether `entity` sleeps.
    pub(crate) fn is_asleep(&self, entity: EntityId) -> bool {
        let id = self.ids.of(entity);
        id.is_some_and(|id| self.ids.entity(id).is_none())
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

/// What a sheet did of the entities of its level.
#[derive(Debug, Clone, Default)]
pub(crate) struct Fates {
    /// Those it hangs elsewhere, or from no one.
    pub(crate) hung: HashSet<PersistentId>,
    /// Those that are gone.
    pub(crate) erased: HashSet<PersistentId>,
}

impl Fates {
    /// Returns whether the sheet says where `id` is.
    pub(crate) fn settle(&self, id: PersistentId) -> bool {
        self.hung.contains(&id) || self.erased.contains(&id)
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
            in_sheets: Arc::default(),
            waiting: Arc::new(self.waiting().into_iter().collect()),
            fates: Arc::default(),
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
