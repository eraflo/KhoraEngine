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

//! Which persistent identity each live entity has, both ways.

use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

/// Which identity each live entity has, both ways.
#[derive(Debug, Clone, Default)]
pub(super) struct PersistentIds {
    /// The entity last given an identity at each index, and that identity.
    by_index: Vec<Option<(EntityId, PersistentId)>>,
    /// The entity each identity was last given to: alive, or out with its zone.
    by_id: HashMap<PersistentId, EntityId, SeededHash>,
    /// How many entities hold an identity, those out with their zone left out.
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
            by_id: HashMap::with_hasher(SeededHash::random()),
            seed,
            ..Self::default()
        }
    }

    /// Returns how many entities hold an identity.
    pub(super) fn len(&self) -> usize {
        self.holders
    }

    /// Returns the identity `entity` holds.
    pub(super) fn of(&self, entity: EntityId) -> Option<PersistentId> {
        let held = self.by_index.get(entity.index as usize)?.as_ref();
        held.filter(|(holder, _)| *holder == entity)
            .map(|(_, id)| *id)
    }

    /// Returns the entity that holds `id`, none while it is out with its zone.
    pub(super) fn entity(&self, id: PersistentId) -> Option<EntityId> {
        let entity = self.by_id.get(&id).copied();
        entity.filter(|entity| self.of(*entity) == Some(id))
    }

    /// Returns whether an entity holds `id`, alive or out with its zone.
    pub(super) fn is_taken(&self, id: PersistentId) -> bool {
        self.by_id.contains_key(&id)
    }

    /// Gives each entity of `people` the identity beside it.
    pub(super) fn bind_all(&mut self, people: &[(EntityId, PersistentId)]) {
        self.reserve(people.len());
        for (entity, id) in people {
            self.bind(*entity, *id);
        }
    }

    /// Makes room for `more` identities.
    pub(super) fn reserve(&mut self, more: usize) {
        self.by_id.reserve(more);
    }

    /// Gives `entity`, alive, the next created identity no one holds.
    pub(super) fn assign_created(&mut self, entity: EntityId) -> PersistentId {
        let id = self.draw();
        self.bind(entity, id);
        id
    }

    /// Returns the next created identity no one holds, given to no one yet.
    fn draw(&mut self) -> PersistentId {
        loop {
            let candidate = PersistentId::seeded(self.seed, self.next);
            self.next += 1;
            if !self.is_taken(candidate) {
                return candidate;
            }
        }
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

    /// Forgets a despawned entity.
    pub(super) fn forget(&mut self, entity: EntityId) {
        if let Some(id) = self.of(entity) {
            self.by_index[entity.index as usize] = None;
            self.holders -= 1;
            self.by_id.remove(&id);
        }
    }

    /// Returns the identity `entity` leaves with, a created one if it had none.
    ///
    /// It is given to no other until [`Self::free`], but by a load.
    pub(super) fn take_out(&mut self, entity: EntityId) -> PersistentId {
        let Some(id) = self.of(entity) else {
            return self.draw();
        };
        self.by_index[entity.index as usize] = None;
        self.holders -= 1;
        id
    }

    /// Frees the identity `id` that `entity` left with, unless another has it since.
    pub(super) fn free(&mut self, entity: EntityId, id: PersistentId) {
        if self.by_id.get(&id) == Some(&entity) {
            self.by_id.remove(&id);
        }
    }

    /// Gives `entity`, alive, the identity `id`, taken from whoever held it.
    pub(super) fn bind(&mut self, entity: EntityId, id: PersistentId) {
        self.forget(entity);
        if let Some(previous) = self.entity(id) {
            // The identity moves: whoever held it is left without one until
            // given another.
            self.by_index[previous.index as usize] = None;
            self.holders -= 1;
        }
        self.by_id.insert(id, entity);
        self.holders += 1;
        let index = entity.index as usize;
        if index >= self.by_index.len() {
            self.by_index.resize(index + 1, None);
        }
        self.by_index[index] = Some((entity, id));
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
    fn an_identity_out_is_no_ones_and_given_to_no_other() {
        let mut ids = PersistentIds::seeded(7);
        let id = ids.next_created();
        ids.bind(entity(4, 0), id);
        assert_eq!(ids.take_out(entity(4, 0)), id);
        assert_eq!(
            (ids.entity(id), ids.of(entity(4, 0)), ids.len()),
            (None, None, 0)
        );
        assert!(ids.is_taken(id));
        assert_ne!(ids.next_created(), id);
        assert_ne!(ids.assign_created(entity(5, 0)), id);
        ids.free(entity(6, 0), id);
        assert!(ids.is_taken(id), "freed by its own entity alone");
        ids.free(entity(4, 0), id);
        assert!(!ids.is_taken(id));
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
