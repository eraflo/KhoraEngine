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

//! The entity slots of a world: ids, generations, and each live entity's metadata.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use crate::ecs::bitset::DomainBitset;
use crate::ecs::domain_locations::DomainLocations;
use crate::ecs::entity::EntityMetadata;
use crate::ecs::pages::zone_table::{ZoneNumber, ZoneTable};
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::ZoneId;

/// A world's entity slots, each with its id and, while alive, its metadata.
#[derive(Clone)]
pub(crate) struct EntityStore {
    /// Every slot ever created: its current id and, while alive, its metadata.
    pub(crate) entities: Vec<(EntityId, Option<EntityMetadata>)>,
    /// Indices freed by a despawn, waiting to be reused.
    pub(crate) freed_entities: Vec<u32>,
    /// Indices held back for a load: not alive, not on the free list, so
    /// neither a spawn nor a recycle can hand them out.
    reserved: DomainBitset,
    /// Indices let go of that a photo laid on the world holds, alive or asleep:
    /// given to no one, so going back to it finds their ids free.
    parked: Vec<u32>,
    /// How many slots hold a live entity.
    ///
    /// Kept rather than counted: the DCC reads it every frame.
    alive: usize,
    /// The zone an entity is of as it comes to life, `None` for the game's own.
    active: ZoneNumber,
    /// The zones its entities are of, and how many each holds.
    zones: ZoneTable,
    /// The entities asleep, sorted by index: those of each zone taken out and not back, by
    /// the number of that taking out.
    ///
    /// Not alive and on no other list, so their ids are given to no one.
    out: BTreeMap<u64, Arc<[EntityId]>>,
    /// The indices of those entities.
    asleep: DomainBitset,
}

impl EntityStore {
    /// Creates a new, empty `EntityStore`.
    pub fn new() -> Self {
        Self {
            entities: Vec::new(),
            freed_entities: Vec::new(),
            reserved: DomainBitset::new(),
            parked: Vec::new(),
            alive: 0,
            active: ZoneNumber::default(),
            zones: ZoneTable::default(),
            out: BTreeMap::new(),
            asleep: DomainBitset::new(),
        }
    }

    /// Creates a store of the entities `living`, all of `zone`, and `nowhere`, never alive.
    pub(crate) fn holding(
        zone: ZoneId,
        living: Vec<(EntityId, DomainLocations)>,
        nowhere: Option<EntityId>,
    ) -> Self {
        let mut store = Self::new();
        let ids = living.iter().map(|(entity, _)| entity).chain(&nowhere);
        let slots = ids.map(|id| id.index + 1).max().unwrap_or(0);
        let slot = |index| {
            (
                EntityId {
                    index,
                    generation: 0,
                },
                None,
            )
        };
        store.entities = (0..slots).map(slot).collect();
        if let Some(nowhere) = nowhere {
            store.entities[nowhere.index as usize].0 = nowhere;
            store.reserved.set(nowhere.index);
        }
        for (entity, _) in &living {
            store.entities[entity.index as usize].0 = *entity;
        }
        store.set_active_zone(Some(zone));
        store.put_in(0, zone, living.into_iter());
        store
    }

    /// Returns the zone an entity is of as it comes to life.
    pub(crate) fn active_zone(&self) -> Option<ZoneId> {
        self.zones.zone(self.active)
    }

    /// Says which zone an entity is of as it comes to life.
    pub(crate) fn set_active_zone(&mut self, zone: Option<ZoneId>) {
        self.active = self.zones.number(zone);
    }

    /// Returns the zones of its entities, with how many live ones each holds.
    pub(crate) fn zones(&self) -> &ZoneTable {
        &self.zones
    }

    /// Returns the zone `id` is of; `None` for one of the game's, or one not alive.
    #[inline]
    pub(crate) fn zone_of(&self, id: EntityId) -> Option<ZoneId> {
        let (held, metadata) = self.entities.get(id.index as usize)?;
        let metadata = metadata.as_ref().filter(|_| *held == id)?;
        self.zones.zone(metadata.zone)
    }

    /// Makes the live entity `id` one of `zone`.
    pub(crate) fn set_zone(&mut self, id: EntityId, zone: Option<ZoneId>) {
        let number = self.zones.number(zone);
        let Some(metadata) = self.get_metadata_mut(id) else {
            return;
        };
        let was = std::mem::replace(&mut metadata.zone, number);
        self.zones.lose(was, 1);
        self.zones.gain(number, 1);
    }

    /// Counts one entity coming to life in the active zone, and returns its metadata.
    fn born(&mut self) -> EntityMetadata {
        self.alive += 1;
        self.zones.gain(self.active, 1);
        EntityMetadata {
            zone: self.active,
            ..EntityMetadata::default()
        }
    }

    /// Allocates a live `EntityId`, recycling a freed index under a new generation.
    pub fn create_entity(&mut self) -> EntityId {
        let metadata = self.born();
        if let Some(index) = self.freed_entities.pop() {
            let index = index as usize;
            let (id_slot, metadata_slot) = &mut self.entities[index];
            id_slot.generation += 1;
            *metadata_slot = Some(metadata);
            *id_slot
        } else {
            let index = self.entities.len() as u32;
            let new_id = EntityId {
                index,
                generation: 0,
            };
            self.entities.push((new_id, Some(metadata)));
            new_id
        }
    }

    /// Holds back an id: allocated like a spawn's, but not alive.
    pub fn reserve(&mut self) -> EntityId {
        let id = if let Some(index) = self.freed_entities.pop() {
            let (id_slot, _) = &mut self.entities[index as usize];
            id_slot.generation += 1;
            *id_slot
        } else {
            let id = EntityId {
                index: self.entities.len() as u32,
                generation: 0,
            };
            self.entities.push((id, None));
            id
        };
        self.reserved.set(id.index);
        id
    }

    /// Returns whether this store is holding `id` back.
    pub(crate) fn is_reserved(&self, id: EntityId) -> bool {
        let slot = self.entities.get(id.index as usize);
        self.reserved.is_set(id.index)
            && slot.is_some_and(|(held, metadata)| *held == id && metadata.is_none())
    }

    /// Brings a reserved id to life; `false` when this store is not holding `id` back.
    pub fn commit_reserved(&mut self, id: EntityId) -> bool {
        if !self.is_reserved(id) {
            return false;
        }
        self.reserved.clear(id.index);
        self.entities[id.index as usize].1 = Some(self.born());
        true
    }

    /// Holds back `id`, a fresh index at the end of the store a reserver already handed out.
    pub(crate) fn hold_fresh(&mut self, id: EntityId) {
        debug_assert_eq!(id.index as usize, self.entities.len());
        self.entities.push((id, None));
        self.reserved.set(id.index);
    }

    /// Holds back a recycled id for a reserver, `None` when no index is free.
    ///
    /// Its generation moves on, so it never names what lived there.
    pub(crate) fn reserve_recycled(&mut self) -> Option<EntityId> {
        let index = self.freed_entities.pop()?;
        let (id_slot, _) = &mut self.entities[index as usize];
        id_slot.generation += 1;
        let id = *id_slot;
        self.reserved.set(index);
        Some(id)
    }

    /// Returns whether a slot freed by a despawn waits to be reused.
    pub(crate) fn has_freed(&self) -> bool {
        !self.freed_entities.is_empty()
    }

    /// Returns how many slots the store holds: alive, dead and held back.
    pub fn slots(&self) -> usize {
        self.entities.len()
    }

    /// Gives a reserved id back to the free list, never having lived.
    pub fn release_reserved(&mut self, id: EntityId) {
        if self.is_reserved(id) {
            self.reserved.clear(id.index);
            self.freed_entities.push(id.index);
        }
    }

    /// Returns the metadata of the live entity `id`, `None` for a stale generation.
    pub(crate) fn get_metadata_mut(&mut self, id: EntityId) -> Option<&mut EntityMetadata> {
        self.entities
            .get_mut(id.index as usize)
            .and_then(|(slot_id, meta)| {
                if slot_id.generation == id.generation {
                    meta.as_mut()
                } else {
                    None
                }
            })
    }

    /// Returns the number of live entities.
    pub fn alive(&self) -> usize {
        self.alive
    }

    /// Returns whether slot `index` holds an entity alive or asleep.
    fn holds(&self, index: u32) -> bool {
        let slot = self.entities.get(index as usize);
        let is_alive = slot.is_some_and(|(_, metadata)| metadata.is_some());
        is_alive || self.asleep.is_set(index)
    }

    /// Returns whether `id` is of a zone taken out, kept for when the zone comes back.
    pub(crate) fn is_asleep(&self, id: EntityId) -> bool {
        let slot = self.entities.get(id.index as usize);
        self.asleep.is_set(id.index) && slot.is_some_and(|(held, _)| *held == id)
    }

    /// Returns how many entities are asleep.
    pub(crate) fn asleep(&self) -> usize {
        self.out.values().map(|entities| entities.len()).sum()
    }

    /// Returns the entities asleep since the taking out `number`, sorted by index.
    pub(crate) fn asleep_under(&self, number: u64) -> Option<&Arc<[EntityId]>> {
        self.out.get(&number)
    }

    /// Returns the number of each taking out that left some asleep.
    pub(crate) fn asleep_numbers(&self) -> Vec<u64> {
        self.out.keys().copied().collect()
    }

    /// Brings back the entities `photo`, taken of this store, holds, under their ids: alive
    /// or asleep, as they were.
    ///
    /// Those made since are gone, their ids never given again. Ids held back for a load stay
    /// so. `below` are the photos laid before this one.
    pub(crate) fn put_back<'p>(
        &mut self,
        photo: &EntityStore,
        below: impl Iterator<Item = &'p EntityStore> + Clone,
    ) {
        let mut gone = Vec::new();
        for (index, slot) in self.entities.iter_mut().enumerate() {
            match photo.entities.get(index) {
                Some((id, Some(metadata))) => {
                    debug_assert_eq!(slot.0, *id, "a parked index was given away");
                    *slot = (*id, Some(*metadata));
                }
                _ => {
                    let was_alive = slot.1.take().is_some();
                    if was_alive && !photo.asleep.is_set(index as u32) {
                        gone.push(index as u32);
                    }
                }
            }
        }
        self.parked.retain(|index| !photo.holds(*index));
        self.alive = photo.alive;
        self.active = photo.active;
        self.zones.clone_from(&photo.zones);
        let fell_asleep = self.asleep.indices();
        gone.extend(fell_asleep.filter(|index| !photo.holds(*index)));
        self.out.clone_from(&photo.out);
        self.asleep.clone_from(&photo.asleep);
        self.let_go(gone, below);
    }

    /// Frees the indices `gone`, or parks those that a photo of `laid` holds.
    fn let_go<'p>(
        &mut self,
        gone: impl IntoIterator<Item = u32>,
        laid: impl Iterator<Item = &'p EntityStore> + Clone,
    ) {
        for index in gone {
            if laid.clone().any(|photo| photo.holds(index)) {
                self.parked.push(index);
            } else {
                self.freed_entities.push(index);
            }
        }
    }

    /// Puts `entities`, all those of `zone`, sorted by index, to sleep under `number`.
    pub(crate) fn take_out(&mut self, number: u64, zone: ZoneId, entities: Arc<[EntityId]>) {
        for entity in &*entities {
            self.entities[entity.index as usize].1 = None;
            self.asleep.set(entity.index);
        }
        self.alive -= entities.len();
        let zone = self.zones.number(Some(zone));
        self.zones.lose(zone, entities.len());
        self.out.insert(number, entities);
    }

    /// Puts `entities`, held back and sorted by index, to sleep under `number`.
    pub(crate) fn fall_asleep(&mut self, number: u64, entities: Arc<[EntityId]>) {
        if entities.is_empty() {
            return;
        }
        for entity in &*entities {
            self.reserved.clear(entity.index);
            self.asleep.set(entity.index);
        }
        self.out.insert(number, entities);
    }

    /// Brings back to life the entities taken out of `zone` under `number`, at `rows`.
    pub(crate) fn put_in(
        &mut self,
        number: u64,
        zone: ZoneId,
        rows: impl ExactSizeIterator<Item = (EntityId, DomainLocations)>,
    ) {
        self.out.remove(&number);
        self.alive += rows.len();
        let zone = self.zones.number(Some(zone));
        self.zones.gain(zone, rows.len());
        for (entity, locations) in rows {
            self.entities[entity.index as usize].1 = Some(EntityMetadata { locations, zone });
            self.asleep.clear(entity.index);
        }
    }

    /// Gives back the ids asleep under `number` that `is_let_go` says, and returns them; one a
    /// photo of `laid` holds waits for it.
    pub(crate) fn let_sleepers_go<'p>(
        &mut self,
        number: u64,
        is_let_go: impl Fn(&EntityId) -> bool,
        laid: impl Iterator<Item = &'p EntityStore> + Clone,
    ) -> Vec<EntityId> {
        let Some(entities) = self.out.remove(&number) else {
            return Vec::new();
        };
        let (gone, kept): (Vec<_>, Vec<_>) = entities.iter().copied().partition(is_let_go);
        if !kept.is_empty() {
            self.out.insert(number, kept.into());
        }
        for entity in &gone {
            self.asleep.clear(entity.index);
        }
        self.let_go(gone.iter().map(|entity| entity.index), laid);
        gone
    }

    /// Holds back, for a load to bring to life, all the entities asleep under `number`.
    pub(crate) fn wake(&mut self, number: u64) {
        let entities = self.out.remove(&number);
        for entity in entities.iter().flat_map(|entities| entities.iter()) {
            self.asleep.clear(entity.index);
            self.reserved.set(entity.index);
        }
    }

    /// Holds back, for a load to bring to life, `entities`, asleep whatever the number.
    pub(crate) fn rouse(&mut self, entities: &[EntityId]) {
        self.take_from_sleepers(entities);
        for entity in entities {
            self.asleep.clear(entity.index);
            self.reserved.set(entity.index);
        }
    }

    /// Puts `entities`, held back or asleep, to sleep under `number` with those that are.
    pub(crate) fn sleep_on(&mut self, number: u64, entities: &[EntityId]) {
        self.take_from_sleepers(entities);
        let mut all = self.out.remove(&number).unwrap_or_default().to_vec();
        all.extend(entities);
        all.sort_unstable_by_key(|entity| entity.index);
        self.fall_asleep(number, all.into());
    }

    fn take_from_sleepers(&mut self, entities: &[EntityId]) {
        let taken: HashSet<&EntityId> = entities.iter().collect();
        self.out.retain(|_, sleepers| {
            if sleepers.iter().any(|entity| taken.contains(entity)) {
                let still = sleepers.iter().filter(|entity| !taken.contains(entity));
                *sleepers = still.copied().collect();
            }
            !sleepers.is_empty()
        });
    }

    /// Returns whether an index is kept for a photo laid on the world.
    pub(crate) fn has_parked(&self) -> bool {
        !self.parked.is_empty()
    }

    /// Frees the indices parked for a photo forgotten, but those one of `laid` holds.
    pub(crate) fn unpark<'p>(&mut self, laid: impl Iterator<Item = &'p EntityStore> + Clone) {
        let parked = std::mem::take(&mut self.parked);
        self.let_go(parked, laid);
    }

    /// Kills the live entity `id` and returns its metadata; its index is freed, or parked
    /// when a photo of `laid`, those laid on the world, holds the entity.
    ///
    /// `None`, changing nothing, when `id` names no live entity.
    pub fn despawn<'p, L>(&mut self, id: EntityId, laid: L) -> Option<EntityMetadata>
    where
        L: IntoIterator<Item = &'p EntityStore, IntoIter: Clone>,
    {
        let (slot, metadata) = self.entities.get_mut(id.index as usize)?;
        if *slot != id {
            return None;
        }
        let metadata = metadata.take()?;
        self.let_go([id.index], laid.into_iter());
        self.zones.lose(metadata.zone, 1);
        self.alive -= 1;
        Some(metadata)
    }

    /// Returns the number of slots, for tests that check slots are recycled.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entities.len()
    }

    /// Returns an iterator over all entity slots in the store.
    pub fn iter(&self) -> std::slice::Iter<'_, (EntityId, Option<EntityMetadata>)> {
        self.entities.iter()
    }

    /// Returns a reference to a specific entity slot by its raw index.
    pub fn get(&self, index: usize) -> Option<&(EntityId, Option<EntityMetadata>)> {
        self.entities.get(index)
    }
}

#[cfg(test)]
mod tests {
    //! The live count: what is alive, not what was ever allocated.

    use super::*;

    /// Whether `id` names a live entity of `store`.
    fn is_alive(store: &EntityStore, id: EntityId) -> bool {
        store
            .get(id.index as usize)
            .is_some_and(|(slot, meta)| *slot == id && meta.is_some())
    }

    #[test]
    fn an_empty_store_has_nothing_alive() {
        assert_eq!(EntityStore::new().alive(), 0);
    }

    #[test]
    fn every_created_entity_is_alive() {
        let mut store = EntityStore::new();
        for expected in 1..=5 {
            store.create_entity();
            assert_eq!(store.alive(), expected);
        }
    }

    #[test]
    fn despawning_a_live_entity_returns_its_metadata_and_counts_one_less() {
        let mut store = EntityStore::new();
        let a = store.create_entity();
        let b = store.create_entity();
        let c = store.create_entity();

        assert!(
            store.despawn(b, None).is_some(),
            "a live entity is despawned"
        );
        assert_eq!(store.alive(), 2);
        assert!(!is_alive(&store, b), "a despawned entity is dead");
        assert!(
            is_alive(&store, a) && is_alive(&store, c),
            "the others live on"
        );
    }

    #[test]
    fn despawning_twice_counts_once() {
        let mut store = EntityStore::new();
        let a = store.create_entity();
        store.create_entity();

        assert!(store.despawn(a, None).is_some());
        assert!(
            store.despawn(a, None).is_none(),
            "a dead entity cannot die again"
        );
        assert_eq!(store.alive(), 1);
    }

    #[test]
    fn despawning_twice_frees_the_index_once() {
        let mut store = EntityStore::new();
        let a = store.create_entity();
        assert!(store.despawn(a, None).is_some());
        assert!(store.despawn(a, None).is_none());

        // One free index, so the second creation allocates a new slot rather
        // than handing the same index out twice.
        let first = store.create_entity();
        let second = store.create_entity();
        assert_ne!(first.index, second.index, "an index was freed twice");
        assert_eq!(store.alive(), 2);
    }

    #[test]
    fn despawning_a_stale_id_changes_nothing() {
        let mut store = EntityStore::new();
        let old = store.create_entity();
        assert!(store.despawn(old, None).is_some());
        let recycled = store.create_entity();
        assert_eq!(recycled.index, old.index, "the freed index is recycled");
        assert_ne!(recycled.generation, old.generation);

        assert!(
            store.despawn(old, None).is_none(),
            "an id of an earlier generation names no live entity"
        );
        assert_eq!(store.alive(), 1);
        assert!(
            is_alive(&store, recycled),
            "the recycled entity is untouched"
        );
    }

    #[test]
    fn despawning_an_unknown_index_changes_nothing() {
        let mut store = EntityStore::new();
        store.create_entity();
        let unknown = EntityId {
            index: 42,
            generation: 0,
        };
        assert!(store.despawn(unknown, None).is_none());
        assert_eq!(store.alive(), 1);
        assert_eq!(store.len(), 1, "no slot is allocated for an unknown id");
    }

    #[test]
    fn a_despawned_index_is_recycled_with_a_new_generation() {
        let mut store = EntityStore::new();
        let a = store.create_entity();
        store.create_entity();
        assert!(store.despawn(a, None).is_some());

        let recycled = store.create_entity();
        assert_eq!(recycled.index, a.index);
        assert_eq!(recycled.generation, a.generation + 1);
        assert_eq!(store.alive(), 2);
        assert_eq!(store.len(), 2, "recycling allocates no new slot");
    }

    #[test]
    fn recycling_many_times_keeps_the_count() {
        let mut store = EntityStore::new();
        let keep = store.create_entity();
        for _ in 0..10 {
            let churn = store.create_entity();
            assert_eq!(store.alive(), 2);
            assert!(store.despawn(churn, None).is_some());
            assert_eq!(store.alive(), 1);
        }
        assert!(is_alive(&store, keep));
        assert_eq!(store.len(), 2, "every churned entity reused one slot");
    }

    #[test]
    fn a_reserved_id_is_not_alive() {
        let mut store = EntityStore::new();
        store.create_entity();
        store.reserve();
        store.reserve();
        assert_eq!(store.alive(), 1);
    }

    #[test]
    fn a_reserved_id_cannot_be_despawned() {
        let mut store = EntityStore::new();
        store.create_entity();
        let held = store.reserve();

        assert!(
            store.despawn(held, None).is_none(),
            "a reserved id is not alive"
        );
        assert_eq!(store.alive(), 1);
        assert!(
            store.commit_reserved(held),
            "a refused despawn leaves the reservation in place"
        );
    }

    #[test]
    fn committing_a_reserved_id_counts_it() {
        let mut store = EntityStore::new();
        store.create_entity();
        let held = store.reserve();

        assert!(store.commit_reserved(held));
        assert_eq!(store.alive(), 2);
        assert!(
            !store.commit_reserved(held),
            "a committed id is no longer held"
        );
        assert_eq!(store.alive(), 2, "a refused commit does not count");
    }

    #[test]
    fn releasing_a_reserved_id_changes_nothing_alive() {
        let mut store = EntityStore::new();
        store.create_entity();
        let held = store.reserve();
        store.release_reserved(held);
        assert_eq!(store.alive(), 1);

        // Reserved on a recycled index, then released.
        let dead = store.create_entity();
        assert!(store.despawn(dead, None).is_some());
        let held = store.reserve();
        assert_eq!(held.index, dead.index, "the reservation recycles the index");
        store.release_reserved(held);
        assert_eq!(store.alive(), 1);
    }

    #[test]
    fn a_committed_reservation_can_be_despawned() {
        let mut store = EntityStore::new();
        let held = store.reserve();
        assert!(store.commit_reserved(held));
        assert!(store.despawn(held, None).is_some());
        assert_eq!(store.alive(), 0);
    }

    #[test]
    fn the_count_matches_the_live_slots_after_a_mixed_sequence() {
        let mut store = EntityStore::new();
        let a = store.create_entity();
        let b = store.create_entity();
        let held = store.reserve();
        let c = store.create_entity();
        assert!(store.despawn(b, None).is_some());
        let released = store.reserve();
        assert!(store.commit_reserved(held));
        store.release_reserved(released);
        store.create_entity();
        assert!(store.despawn(a, None).is_some());
        assert!(store.despawn(a, None).is_none());
        assert!(store.despawn(c, None).is_some());
        store.create_entity();

        let live = store.iter().filter(|(_, meta)| meta.is_some()).count();
        assert_eq!(store.alive(), live);
        assert_eq!(live, 3);
    }
}
