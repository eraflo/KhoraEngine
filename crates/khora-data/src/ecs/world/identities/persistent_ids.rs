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

//! Which persistent identity each entity has, alive or asleep, both ways.

use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use crate::ecs::bitset::DomainBitset;
use crate::ecs::shared::Shared;

/// How many parts the holders are kept in by identity.
const PARTS: usize = 64;

/// How many indices in a row are kept together.
const BLOCK: usize = 1024;

/// The entity that holds an identity at an index, and that identity.
type Held = Option<(EntityId, PersistentId)>;

/// Which identity each entity has, alive or asleep with its zone, both ways.
///
/// A copy shares its parts until one of the two writes there: giving one identity copies a
/// few, however many there are.
#[derive(Debug, Clone, Default)]
pub(in crate::ecs::world) struct PersistentIds {
    /// The entity that holds an identity at each index, and that identity.
    by_index: Vec<Shared<Vec<Held>>>,
    /// The entity that holds each identity, by [`Self::part_of`]; no part until one is held.
    by_id: Vec<Shared<HashMap<PersistentId, EntityId, SeededHash>>>,
    hash: SeededHash,
    /// The indices of the holders asleep.
    asleep: DomainBitset,
    /// How many live entities hold an identity.
    holders: usize,
    /// What this world's created identities are drawn from.
    seed: u64,
    /// The number of the next created identity, each number given once.
    next: u64,
}

impl PersistentIds {
    /// Creates no identity yet, the created ones to be drawn from `seed`.
    pub(super) fn seeded(seed: u64) -> Self {
        Self {
            hash: SeededHash::random(),
            seed,
            ..Self::default()
        }
    }

    /// Returns how many live entities hold an identity.
    pub(super) fn len(&self) -> usize {
        self.holders
    }

    /// Returns the identity `entity` holds, alive or asleep.
    pub(super) fn of(&self, entity: EntityId) -> Option<PersistentId> {
        let block = self.by_index.get(entity.index as usize / BLOCK)?;
        let held = block[entity.index as usize % BLOCK].as_ref();
        held.filter(|(holder, _)| *holder == entity)
            .map(|(_, id)| *id)
    }

    /// Returns the entity that holds `id`, alive or asleep.
    pub(in crate::ecs::world) fn holder(&self, id: PersistentId) -> Option<EntityId> {
        self.by_id.get(self.part_of(id))?.get(&id).copied()
    }

    /// Returns the live entity that holds `id`.
    pub(in crate::ecs::world) fn entity(&self, id: PersistentId) -> Option<EntityId> {
        let holder = self.holder(id);
        holder.filter(|entity| !self.asleep.is_set(entity.index))
    }

    /// Returns whether an entity holds `id`, alive or asleep.
    pub(super) fn is_taken(&self, id: PersistentId) -> bool {
        self.holder(id).is_some()
    }

    /// Gives each entity of `people` the identity beside it.
    pub(in crate::ecs::world) fn bind_all(&mut self, people: &[(EntityId, PersistentId)]) {
        self.reserve(people.len());
        for (entity, id) in people {
            self.bind(*entity, *id);
        }
    }

    /// Makes room for `more` identities.
    pub(super) fn reserve(&mut self, more: usize) {
        let more = more / PARTS;
        if more > 0 {
            for part in self.parts() {
                part.reserve(more);
            }
        }
    }

    /// Gives `entity`, alive, the next created identity no one holds.
    pub(super) fn assign_created(&mut self, entity: EntityId) -> PersistentId {
        self.count_held();
        let id = PersistentId::seeded(self.seed, self.next);
        self.next += 1;
        self.bind(entity, id);
        id
    }

    /// Returns the created identity [`Self::assign_created`] would give next, without giving it.
    pub(super) fn next_created(&self) -> PersistentId {
        (self.next..)
            .map(|number| PersistentId::seeded(self.seed, number))
            .find(|candidate| !self.is_taken(*candidate))
            .unwrap_or_else(|| PersistentId::seeded(self.seed, self.next))
    }

    /// Returns the number of the next created identity.
    pub(super) fn next_number(&self) -> u64 {
        self.next
    }

    /// Creates identities from the number `next` on.
    pub(super) fn go_on_from(&mut self, next: u64) {
        self.next = next;
    }

    /// Counts as given the created identities next in turn that entities hold already.
    pub(super) fn count_held(&mut self) {
        while self.is_taken(PersistentId::seeded(self.seed, self.next)) {
            self.next += 1;
        }
    }

    /// Forgets an entity that is gone, or whose identity goes to another.
    pub(super) fn forget(&mut self, entity: EntityId) {
        let Some(id) = self.of(entity) else {
            return;
        };
        *self.at(entity.index) = None;
        let part = self.part_of(id);
        self.parts()[part].remove(&id);
        if self.asleep.is_set(entity.index) {
            self.asleep.clear(entity.index);
        } else {
            self.holders -= 1;
        }
    }

    /// Puts `entity`, alive, to sleep; returns the identity it keeps, a created one if it had none.
    ///
    /// It is given to no other while the entity sleeps, but by a load.
    pub(in crate::ecs::world) fn put_to_sleep(&mut self, entity: EntityId) -> PersistentId {
        let id = self.of(entity);
        let id = id.unwrap_or_else(|| self.assign_created(entity));
        self.asleep.set(entity.index);
        self.holders -= 1;
        id
    }

    /// Gives `entity`, alive, the identity `id`, taken from whoever held it.
    pub(in crate::ecs::world) fn bind(&mut self, entity: EntityId, id: PersistentId) {
        self.forget(entity);
        // The identity moves: whoever held it is left without one until given another.
        if let Some(previous) = self.holder(id) {
            self.forget(previous);
        }
        let part = self.part_of(id);
        self.parts()[part].insert(id, entity);
        *self.at(entity.index) = Some((entity, id));
        self.holders += 1;
    }

    /// Returns which part of `by_id` holds `id`: of bits its map does not place it by.
    fn part_of(&self, id: PersistentId) -> usize {
        (self.hash.hash_one(id) >> 32) as usize % PARTS
    }

    fn parts(&mut self) -> &mut [Shared<HashMap<PersistentId, EntityId, SeededHash>>] {
        if self.by_id.is_empty() {
            let part = || Shared::new(HashMap::with_hasher(self.hash));
            self.by_id = std::iter::repeat_with(part).take(PARTS).collect();
        }
        &mut self.by_id
    }

    /// Returns the place of the identity held at `index`.
    fn at(&mut self, index: u32) -> &mut Held {
        let (block, at) = (index as usize / BLOCK, index as usize % BLOCK);
        while self.by_index.len() <= block {
            self.by_index.push(Shared::new(vec![None; BLOCK]));
        }
        &mut self.by_index[block][at]
    }
}

/// Builds the hasher of a map by identity.
///
/// An identity is mixed already, but a file may hold any: the seed, drawn for each world,
/// keeps a file from choosing identities that collide.
#[derive(Debug, Clone, Copy, Default)]
struct SeededHash(u64);

impl SeededHash {
    fn random() -> Self {
        Self(PersistentId::random_authored().to_bits())
    }
}

impl BuildHasher for SeededHash {
    type Hasher = IdentityHasher;

    fn build_hasher(&self) -> IdentityHasher {
        IdentityHasher(self.0)
    }
}

/// Hashes the one word an identity is.
struct IdentityHasher(u64);

impl Hasher for IdentityHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write_u64(&mut self, word: u64) {
        // A multiplication whose two halves are folded: each bit of the word reaches all.
        let wide = u128::from(self.0 ^ word) * 0x9e37_79b9_7f4a_7c15;
        self.0 = (wide as u64) ^ ((wide >> 64) as u64);
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.write_u64(u64::from(*byte));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entity(index: u32, generation: u32) -> EntityId {
        EntityId { index, generation }
    }

    #[test]
    fn an_index_used_again_does_not_answer_for_the_entity_before() {
        let mut ids = PersistentIds::seeded(7);
        let first = ids.assign_created(entity(3, 0));
        ids.forget(entity(3, 0));
        assert_eq!(ids.of(entity(3, 1)), None);
        let second = ids.assign_created(entity(3, 1));
        assert_ne!(first, second);
        // The entity before is gone already: forgetting it again takes nothing.
        ids.forget(entity(3, 0));
        assert_eq!(ids.of(entity(3, 1)), Some(second));
        assert_eq!((ids.entity(first), ids.len()), (None, 1));
    }

    #[test]
    fn an_identity_that_moves_leaves_its_holder_without_one() {
        let mut ids = PersistentIds::seeded(7);
        let id = ids.assign_created(entity(0, 0));
        ids.bind(entity(5, 0), id);
        assert_eq!(ids.of(entity(0, 0)), None);
        assert_eq!(ids.entity(id), Some(entity(5, 0)));
        assert_eq!(ids.len(), 1);
    }

    #[test]
    fn an_identity_asleep_is_no_live_entitys_and_given_to_no_other() {
        let mut ids = PersistentIds::seeded(7);
        let id = ids.next_created();
        ids.bind(entity(4, 0), id);
        assert_eq!(ids.put_to_sleep(entity(4, 0)), id);
        assert_eq!((ids.entity(id), ids.len()), (None, 0));
        assert_eq!(
            (ids.holder(id), ids.of(entity(4, 0))),
            (Some(entity(4, 0)), Some(id))
        );
        assert!(ids.is_taken(id));
        assert_ne!(ids.next_created(), id);
        assert_ne!(ids.assign_created(entity(5, 0)), id);
        ids.forget(entity(4, 1));
        assert!(ids.is_taken(id), "freed by its own entity alone");
        ids.forget(entity(4, 0));
        assert!(!ids.is_taken(id));
        assert_eq!(ids.len(), 1);
    }

    #[test]
    fn an_identity_taken_from_a_sleeper_or_woken_counts_one_holder() {
        let mut ids = PersistentIds::seeded(7);
        let id = ids.assign_created(entity(4, 0));
        ids.put_to_sleep(entity(4, 0));
        ids.bind(entity(4, 0), id);
        assert_eq!((ids.entity(id), ids.len()), (Some(entity(4, 0)), 1));
        ids.put_to_sleep(entity(4, 0));
        ids.bind(entity(5, 0), id);
        assert_eq!(ids.of(entity(4, 0)), None);
        assert_eq!((ids.entity(id), ids.len()), (Some(entity(5, 0)), 1));
    }

    #[test]
    fn close_identities_have_far_hashes() {
        let hash = SeededHash(1);
        let low: std::collections::HashSet<u64> = (0..4096)
            .map(|n| hash.hash_one(PersistentId::authored(n << 32)) & 0xffff)
            .collect();
        assert!(low.len() > 3500, "{} distinct of 4096", low.len());
    }
}
