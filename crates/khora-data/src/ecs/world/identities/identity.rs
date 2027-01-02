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

use std::sync::{Mutex, MutexGuard, PoisonError};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_core::sync::LockExt;

use super::persistent_ids::PersistentIds;
use crate::ecs::shared::Shared;
use crate::ecs::world::World;

/// The world's identities, behind the lock that lets a `&World` give an
/// entity its identity the first time it is asked.
#[derive(Debug, Default)]
pub(crate) struct IdentityCell(Mutex<Shared<PersistentIds>>);

impl IdentityCell {
    /// Creates no identity yet, the created ones to be drawn from `seed`.
    pub(crate) fn seeded(seed: u64) -> Self {
        Self(Mutex::new(Shared::new(PersistentIds::seeded(seed))))
    }

    /// Returns the identities as they are now, shared with these until either gives one.
    pub(crate) fn photo(&self) -> Self {
        Self(Mutex::new(self.lock().clone()))
    }

    /// Returns the entity that holds `id`, alive or asleep.
    pub(in crate::ecs::world) fn holder(&self, id: PersistentId) -> Option<EntityId> {
        self.lock().holder(id)
    }

    /// Returns the identity `entity` holds, alive or asleep.
    pub(in crate::ecs::world) fn of(&self, entity: EntityId) -> Option<PersistentId> {
        self.lock().of(entity)
    }

    /// Puts back the identities `photo`, taken of these, holds; no created one is given twice.
    pub(crate) fn put_back(&mut self, photo: &Self) {
        let next = self.get_mut().next_number();
        *self = photo.photo();
        // Written only when it moved: the identities stay shared otherwise.
        let ids = self.get_mut();
        if ids.next_number() != next {
            ids.go_on_from(next);
        }
    }

    /// Locks the identities from a shared world.
    ///
    /// A poisoned lock is taken as it is: every write is one insert or
    /// remove, so a panic leaves the maps whole.
    fn lock(&self) -> MutexGuard<'_, Shared<PersistentIds>> {
        self.0.lock_recovered()
    }

    /// Returns the identities from an exclusive world, taking no lock.
    ///
    /// Read, they stay shared with a photo; written, they are made the world's own.
    pub(crate) fn get_mut(&mut self) -> &mut Shared<PersistentIds> {
        self.0.get_mut().unwrap_or_else(PoisonError::into_inner)
    }
}

impl World {
    /// Returns the identity a save knows `entity` by, giving it a created one on first ask.
    ///
    /// `None` for an entity that is not alive.
    pub fn persistent_id(&self, entity: EntityId) -> Option<PersistentId> {
        if !self.contains(entity) {
            return None;
        }
        let mut ids = self.identity.lock();
        let id = ids.of(entity);
        Some(id.unwrap_or_else(|| ids.assign_created(entity)))
    }

    /// Gives a created identity to every live entity that has none.
    pub(in crate::ecs::world) fn identify_all(&self) {
        let mut ids = self.identity.lock();
        // Only the living hold one: as many as them, and none lacks it.
        let missing = self.entities.alive() - ids.len();
        if missing == 0 {
            return;
        }
        ids.reserve(missing);
        for (entity, metadata) in self.entities.iter() {
            if metadata.is_some() && ids.of(*entity).is_none() {
                ids.assign_created(*entity);
            }
        }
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
        self.identity.lock().entity(id)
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
        if let Some(id) = ids.of(entity).filter(|id| !id.is_created()) {
            return Some(id);
        }
        let id = loop {
            let candidate = PersistentId::random_authored();
            if !ids.is_taken(candidate) {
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

    /// Gives each entity of `people`, all alive, the identity beside it.
    pub(crate) fn identify(&mut self, people: &[(EntityId, PersistentId)]) {
        self.identity.get_mut().bind_all(people);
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

    /// Forgets the identity of an entity gone, if it had one.
    pub(crate) fn forget_identity(&mut self, entity: EntityId) {
        let ids = self.identity.get_mut();
        if ids.of(entity).is_some() {
            ids.forget(entity);
        }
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
