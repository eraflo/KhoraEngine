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

//! The entities asleep: those of a zone left, their ids kept for when it comes back.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ReservationHold};

use crate::ecs::bitset::DomainBitset;
use crate::ecs::world::laid::LaidSheet;
use crate::ecs::world::World;

/// Source of the number of each taking out in this process.
static NEXT_TAKEN: AtomicU64 = AtomicU64::new(1);

/// The number those that wait sleep under, one no taking out has.
const WAITING: u64 = 0;

/// The entities that fell asleep with one zone, as it was taken out of its world.
#[derive(Debug, Clone)]
pub(crate) struct Sleepers {
    /// The number of that taking out, one no other has.
    pub(crate) number: u64,
    /// Sorted by index.
    pub(crate) entities: Arc<[EntityId]>,
}

impl Sleepers {
    /// Creates the sleepers of a taking out of its own: `entities`, in any order.
    pub(crate) fn of(mut entities: Vec<EntityId>) -> Self {
        entities.sort_unstable_by_key(|entity| entity.index);
        Self {
            number: NEXT_TAKEN.fetch_add(1, Ordering::Relaxed),
            entities: entities.into(),
        }
    }

    /// Creates the sleepers that wait for one gone elsewhere: `entities`, in any order.
    pub(crate) fn waiting(entities: Vec<EntityId>) -> Self {
        Self {
            number: WAITING,
            ..Self::of(entities)
        }
    }

    /// Returns whether `entity` is one of them.
    pub(crate) fn hold(&self, entity: EntityId) -> bool {
        let found = (self.entities).binary_search_by_key(&entity.index, |one| one.index);
        found.is_ok_and(|at| self.entities[at] == entity)
    }
}

impl World {
    /// Returns whether `entity` is of a zone left, its id kept for when the zone comes back.
    pub fn is_asleep(&self, entity: EntityId) -> bool {
        self.entities.is_asleep(entity)
    }

    /// Returns how many entities are asleep.
    pub fn asleep_count(&self) -> usize {
        self.entities.asleep()
    }

    /// Gives back the id of every entity asleep: no zone left comes back.
    pub fn forget_sleepers(&mut self) {
        for number in self.entities.asleep_numbers() {
            self.let_sleepers_go(number, |_| true);
        }
    }

    /// Returns the identity of `entity`, given one on first ask if it is alive, or asleep.
    pub(crate) fn identity_even_asleep(&self, entity: EntityId) -> Option<PersistentId> {
        let alive = self.persistent_id(entity);
        alive.or_else(|| self.identity.of(entity))
    }

    /// Returns the entity asleep that holds `id`.
    pub(crate) fn sleeper_known_as(&self, id: PersistentId) -> Option<EntityId> {
        let holder = self.identity.holder(id);
        holder.filter(|entity| self.is_asleep(*entity))
    }

    /// Returns those that fell asleep at the taking out `number` and are still.
    pub(crate) fn sleepers(&self, number: u64) -> Option<Sleepers> {
        let entities = Arc::clone(self.entities.asleep_under(number)?);
        Some(Sleepers { number, entities })
    }

    /// Has `sleepers`, ids `hold` holds back, be asleep, known as `people` says.
    ///
    /// Returns `false`, changing nothing, if `hold` does not hold one of them back.
    pub(crate) fn bring_asleep(
        &mut self,
        sleepers: &Sleepers,
        people: &[(EntityId, PersistentId)],
        hold: &ReservationHold,
    ) -> bool {
        self.settle_reservations();
        let mut ids = sleepers.entities.iter();
        if !ids.all(|entity| self.entities.is_reserved(*entity)) || !hold.commit(&sleepers.entities)
        {
            return false;
        }
        (self.entities).fall_asleep(sleepers.number, Arc::clone(&sleepers.entities));
        let ids = self.identity.get_mut();
        for (entity, id) in people {
            // One the world has already keeps its identity.
            if ids.holder(*id).is_none() {
                ids.bind(*entity, *id);
                ids.put_to_sleep(*entity);
            }
        }
        true
    }

    /// Holds back `woken`, asleep, for a load to bring to life; the others that sleep under
    /// `number` are let go.
    pub(crate) fn wake(&mut self, number: Option<u64>, woken: &[EntityId]) {
        if let Some(number) = number {
            let mut are_woken = DomainBitset::new();
            for entity in woken {
                are_woken.set(entity.index);
            }
            self.let_sleepers_go(number, |entity| !are_woken.is_set(entity.index));
            self.entities.wake(number);
            self.departures.cancel(number);
        }
        let asleep = woken.iter().copied();
        let asleep: Vec<_> = asleep.filter(|entity| self.is_asleep(*entity)).collect();
        if !asleep.is_empty() {
            self.entities.rouse(&asleep);
        }
    }

    /// Returns who waits for one gone elsewhere, which their level hangs them from.
    pub(crate) fn waiting(&self) -> Vec<PersistentId> {
        let waiting = self.entities.asleep_under(WAITING);
        let waiting = waiting.into_iter().flat_map(|waiting| waiting.iter());
        let known = waiting.filter_map(|entity| self.identity.of(*entity));
        known.collect()
    }

    /// Has `people`, asleep or held back by `hold`, sleep until the one they hang from is there.
    pub(crate) fn have_wait(
        &mut self,
        people: &[(EntityId, PersistentId)],
        hold: &ReservationHold,
    ) {
        if people.is_empty() {
            return;
        }
        self.settle_reservations();
        let held = people.iter().filter(|(one, _)| !self.is_asleep(*one));
        let held: Vec<_> = held.copied().collect();
        let entities: Vec<_> = held.iter().map(|(entity, _)| *entity).collect();
        let are_held = hold.commit(&entities);
        debug_assert!(are_held, "their ids are the load's");
        let ids = self.identity.get_mut();
        for (entity, id) in held {
            ids.bind(entity, id);
            ids.put_to_sleep(entity);
        }
        let entities: Vec<_> = people.iter().map(|(entity, _)| *entity).collect();
        self.entities.sleep_on(WAITING, &entities);
    }

    /// Gives back the ids asleep under `number` that `is_let_go` says; returns how many.
    pub(crate) fn let_sleepers_go(
        &mut self,
        number: u64,
        is_let_go: impl Fn(&EntityId) -> bool,
    ) -> usize {
        let laid = self.laid.iter().map(LaidSheet::entities);
        let gone = self.entities.let_sleepers_go(number, is_let_go, laid);
        for entity in &gone {
            self.forget_identity(*entity);
        }
        gone.len()
    }
}

#[cfg(test)]
mod tests {
    use khora_core::ecs::{PersistentId, ZoneId};

    use crate::ecs::World;

    /// **The ids of all zones left are given back at once**, and those alive keep theirs.
    #[test]
    fn every_sleeper_is_forgotten_and_no_one_else() {
        let mut world = World::new();
        let hero = world.spawn(());
        let known = world.persistent_id(hero).expect("alive");
        let mut asleep = Vec::new();
        for name in ["wood", "cave"] {
            let zone = ZoneId::named(name);
            world.set_active_zone(Some(zone));
            asleep.push(world.spawn(()));
            drop(world.take_zone_out(zone));
        }
        let ids = asleep.iter().map(|one| world.identity_even_asleep(*one));
        let ids: Vec<_> = ids.map(|id| id.expect("asleep")).collect();
        assert_eq!(world.asleep_count(), 2);

        world.forget_sleepers();

        assert_eq!(world.asleep_count(), 0);
        for (one, id) in asleep.iter().zip(ids) {
            assert!(!world.is_asleep(*one) && !world.contains(*one));
            assert_eq!(world.holder_of(id), None);
        }
        assert_eq!(world.entity_with_id(known), Some(hero));
    }
    /// **One waits under the id it slept under**, or a new one, and is asleep under that number
    /// alone; waking it takes no other with it, and its zone coming back leaves it asleep.
    #[test]
    fn one_waits_apart_from_those_of_its_zone() {
        let mut world = World::new();
        let zone = ZoneId::named("wood");
        world.set_active_zone(Some(zone));
        let [lid, tree] = [(), ()].map(|()| world.spawn(()));
        let known = world.persistent_id(lid).expect("alive");
        let number = world.take_zone_out(zone).sleepers().number;
        let hold = world.hold_reservations();
        let new = (hold.reserve(), PersistentId::authored(7));

        world.have_wait(&[(lid, known), new], &hold);

        assert_eq!(world.waiting(), [known, new.1]);
        assert_eq!(world.sleeper_known_as(known), Some(lid));
        let left = world.sleepers(number).expect("the tree is asleep");
        assert_eq!(*left.entities, [tree]);

        world.wake(Some(number), &[tree]);
        assert_eq!(world.waiting(), [known, new.1]);
        world.wake(None, &[lid]);
        assert_eq!(world.waiting(), [new.1]);
        assert!(!world.is_asleep(lid) && world.is_asleep(new.0));
    }
}
