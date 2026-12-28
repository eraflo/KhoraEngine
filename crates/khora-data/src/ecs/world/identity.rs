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

//! Each entity's persistent identity, kept beside it rather than as a
//! component, and entity ids reserved ahead of a load.
//! See the book: concepts/ecs.md, "The storage model".

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_core::sync::LockExt;

use super::World;

/// Which identity each live entity has, both ways.
#[derive(Debug, Clone, Default)]
pub(crate) struct PersistentIds {
    by_entity: HashMap<EntityId, PersistentId>,
    by_id: HashMap<PersistentId, EntityId>,
    /// What this world's created identities are drawn from.
    seed: u64,
    /// The number of the next created identity, each number given once.
    next: u64,
}

impl PersistentIds {
    /// Gives `entity` the next created identity no one holds.
    pub(crate) fn assign_created(&mut self, entity: EntityId) -> PersistentId {
        let id = loop {
            let candidate = PersistentId::seeded(self.seed, self.next);
            self.next += 1;
            if !self.by_id.contains_key(&candidate) {
                break candidate;
            }
        };
        self.bind(entity, id);
        id
    }

    /// Returns the created identity [`Self::assign_created`] would give next, without giving it.
    pub(crate) fn next_created(&self) -> PersistentId {
        (self.next..)
            .map(|number| PersistentId::seeded(self.seed, number))
            .find(|candidate| !self.by_id.contains_key(candidate))
            .unwrap_or_else(|| PersistentId::seeded(self.seed, self.next))
    }

    /// Counts as given the created identities next in turn that entities hold already.
    fn count_held(&mut self) {
        while self
            .by_id
            .contains_key(&PersistentId::seeded(self.seed, self.next))
        {
            self.next += 1;
        }
    }

    /// Forgets a despawned entity.
    pub(crate) fn forget(&mut self, entity: EntityId) {
        if let Some(id) = self.by_entity.remove(&entity) {
            self.by_id.remove(&id);
        }
    }

    fn bind(&mut self, entity: EntityId, id: PersistentId) {
        self.forget(entity);
        if let Some(previous) = self.by_id.insert(id, entity) {
            // The identity moves: whoever held it is left without one until
            // given another.
            self.by_entity.remove(&previous);
        }
        self.by_entity.insert(entity, id);
    }
}

/// The world's identities, behind the lock that lets a `&World` give an
/// entity its identity the first time it is asked.
#[derive(Debug, Default)]
pub(crate) struct IdentityCell(Mutex<PersistentIds>);

impl IdentityCell {
    /// Creates no identity yet, the created ones to be drawn from `seed`.
    pub(crate) fn seeded(seed: u64) -> Self {
        Self(Mutex::new(PersistentIds {
            seed,
            ..PersistentIds::default()
        }))
    }

    /// Locks the identities from a shared world.
    ///
    /// A poisoned lock is taken as it is: every write is one insert or
    /// remove, so a panic leaves the maps whole.
    fn lock(&self) -> MutexGuard<'_, PersistentIds> {
        self.0.lock_recovered()
    }

    /// Returns the identities from an exclusive world, taking no lock.
    pub(crate) fn get_mut(&mut self) -> &mut PersistentIds {
        self.0.get_mut().unwrap_or_else(PoisonError::into_inner)
    }
}

impl World {
    /// Returns the identity a save knows `entity` by, giving it a created one on first ask.
    ///
    /// `None` for an entity that is not alive.
    pub fn persistent_id(&self, entity: EntityId) -> Option<PersistentId> {
        let mut ids = self.identity.lock();
        if let Some(id) = ids.by_entity.get(&entity) {
            return Some(*id);
        }
        self.contains(entity).then(|| ids.assign_created(entity))
    }

    /// Returns the created identity the next entity numbered would take, without giving it.
    pub(crate) fn next_created_id(&self) -> PersistentId {
        self.identity.lock().next_created()
    }

    /// Counts the identity [`Self::next_created_id`] said as given, once an entity holds it.
    ///
    /// Without it, the identity would be given again once that entity is gone.
    pub(crate) fn count_created_ids(&mut self) {
        self.identity.get_mut().count_held();
    }

    /// Returns the live entity known by `id`.
    ///
    /// An entity never asked for its identity, saved or loaded has none, so no id finds it.
    pub fn entity_with_id(&self, id: PersistentId) -> Option<EntityId> {
        self.identity.lock().by_id.get(&id).copied()
    }

    /// Tags `entity` as authored with a random identity, and returns it.
    ///
    /// An entity already authored keeps its identity.
    pub fn mark_authored(&mut self, entity: EntityId) -> Option<PersistentId> {
        if !self.contains(entity) {
            return None;
        }
        // Read without asking: re-tagging needs no created number first.
        let ids = self.identity.get_mut();
        if let Some(id) = ids.by_entity.get(&entity) {
            if !id.is_created() {
                return Some(*id);
            }
        }
        let id = loop {
            let candidate = PersistentId::random_authored();
            if !ids.by_id.contains_key(&candidate) {
                break candidate;
            }
        };
        ids.bind(entity, id);
        Some(id)
    }

    /// Gives `entity` the identity `id`, as a load does.
    ///
    /// An entity that held `id` before loses it: an identity names one entity.
    pub fn set_persistent_id(&mut self, entity: EntityId, id: PersistentId) {
        if self.contains(entity) {
            self.identity.get_mut().bind(entity, id);
        }
    }

    /// Reserves an entity id for a load: not alive, and handed to no one until spawned or released.
    pub fn reserve_entity(&mut self) -> EntityId {
        self.settle_reservations();
        let entity = if self.entities.has_freed() {
            self.entities.reserve()
        } else if let Some(ready) = self.reserver.take_ready() {
            // Held back for the reserver already: reserved as it is, once a
            // fresh index a hold gave back meanwhile has its slot.
            self.settle_reservations();
            ready
        } else {
            // A slot past the end of the store, its index claimed from the
            // reserver first: see `create_entity`.
            let entity = EntityId {
                index: self.reserver.claim_fresh(),
                generation: 0,
            };
            self.settle_reservations();
            entity
        };
        self.after_allocation();
        entity
    }

    /// Brings a reserved id to life as an empty entity.
    ///
    /// Returns `false` when `entity` is not an id this world is holding back.
    pub fn spawn_reserved(&mut self, entity: EntityId) -> bool {
        // The entity a reference to nothing names stays nothing.
        if self.nowhere == Some(entity) {
            return false;
        }
        self.entities.commit_reserved(entity)
    }

    /// Gives `entity` the next created identity no one holds.
    pub(crate) fn assign_created_id(&mut self, entity: EntityId) {
        if self.contains(entity) {
            self.identity.get_mut().assign_created(entity);
        }
    }

    /// Forgets the identity of a despawned entity, if it had one.
    pub(crate) fn forget_identity(&mut self, entity: EntityId) {
        self.identity.get_mut().forget(entity);
    }

    /// Returns the entity a reference to nothing names in this world, if reserved.
    ///
    /// A load gives it to a reference it cannot bind. It is reserved once per
    /// world, never alive and never handed to a spawn, so such a reference
    /// never comes to name a live entity.
    pub fn nowhere_entity(&self) -> Option<EntityId> {
        self.nowhere
    }

    pub(crate) fn nowhere(&mut self) -> EntityId {
        if let Some(entity) = self.nowhere {
            return entity;
        }
        let entity = self.reserve_entity();
        self.nowhere = Some(entity);
        entity
    }

    /// Gives a reserved id back, never having lived.
    ///
    /// The entity a reference to nothing names is never given back: references hold it.
    pub fn release_reserved(&mut self, entity: EntityId) {
        if self.nowhere == Some(entity) {
            return;
        }
        self.entities.release_reserved(entity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecs::Transform;

    const SEED: u64 = 0x1d_5eed;

    /// Spawns an entity in `world`.
    fn spawn(world: &mut World) -> EntityId {
        world.spawn(Transform::identity())
    }

    /// The identity said to come next is the one the next entity asked is
    /// given, and saying it gives it to no one.
    #[test]
    fn the_next_created_id_is_the_one_given_next() {
        let mut world = World::with_identity_seed(SEED);
        for n in 0..8 {
            let next = world.next_created_id();
            assert_eq!(next, PersistentId::seeded(SEED, n));
            assert_eq!(world.next_created_id(), next, "asked twice");
            assert_eq!(world.entity_with_id(next), None, "given by asking");
            let entity = spawn(&mut world);
            assert_eq!(world.persistent_id(entity), Some(next), "number {n}");
        }
    }

    /// An identity already held is passed over for the next one, whatever
    /// numbers are held after it.
    #[test]
    fn an_id_already_held_gives_way_to_the_next() {
        let mut world = World::with_identity_seed(SEED);
        for held in [0, 1, 5] {
            let entity = spawn(&mut world);
            world.set_persistent_id(entity, PersistentId::seeded(SEED, held));
        }
        for free in [2, 3, 4, 6] {
            let expected = PersistentId::seeded(SEED, free);
            assert_eq!(world.next_created_id(), expected, "number {free}");
            let entity = spawn(&mut world);
            assert_eq!(world.persistent_id(entity), Some(expected));
        }
    }

    /// An identity said to come next, then given by hand and counted, is not given again.
    #[test]
    fn a_counted_id_is_not_given_again() {
        let mut world = World::with_identity_seed(SEED);
        let next = world.next_created_id();
        let entity = spawn(&mut world);
        world.set_persistent_id(entity, next);
        world.count_created_ids();
        assert!(world.despawn(entity));
        assert_eq!(world.next_created_id(), PersistentId::seeded(SEED, 1));
    }

    /// An identity given once is not given again, its entity gone or not.
    #[test]
    fn the_id_of_a_despawned_entity_is_not_given_again() {
        let mut world = World::with_identity_seed(SEED);
        let gone = spawn(&mut world);
        let id = world.persistent_id(gone).expect("alive");
        assert!(world.despawn(gone));
        let after = spawn(&mut world);
        assert_ne!(world.next_created_id(), id);
        assert_ne!(world.persistent_id(after), Some(id));
    }
}
