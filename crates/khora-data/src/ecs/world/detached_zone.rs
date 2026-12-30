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

//! The entities of a zone, out of the world they were taken from.

use std::collections::{BTreeMap, HashMap};
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{EntityReserver, PersistentId, ZoneId};
use khora_core::sync::LockExt;

use super::clock::WorldClock;
use super::identity::IdentityCell;
use super::row_copy::RowWriter;
use super::sleepers::Sleepers;
use super::{next_instance_id, World, WorldPhoto};
use crate::ecs::bitset::DomainBitset;
use crate::ecs::domain_locations::DomainLocations;
use crate::ecs::entity_store::EntityStore;
use crate::ecs::page::PageIndex;
use crate::ecs::page_group::PageGroup;
use crate::ecs::shared::Shared;
use crate::ecs::storage::StorageManager;
use crate::ecs::{ComponentPage, ComponentRegistry, LooseRows, SemanticDomain};

/// Source of the number of each taking out in this process.
static NEXT_TAKEN: AtomicU64 = AtomicU64::new(1);

/// What a zone keeps of the world it left, as it was then.
struct Origin {
    registry: ComponentRegistry,
    clock: WorldClock,
    /// What a reference to nothing names there.
    nowhere: Option<EntityId>,
}

/// All a zone held when it was taken out of its world, to be read, put back in, or forgotten.
///
/// Dropped without either, its entities stay asleep: their ids are given to no one, and a load
/// of the zone brings them back under those.
#[must_use = "put it back in the world, or have the world forget it"]
pub struct DetachedZone {
    zone: ZoneId,
    /// The number its entities sleep under in its world, one no other taking out has.
    number: u64,
    /// Its entities, each with the identity a save knows it by.
    people: Vec<(EntityId, PersistentId)>,
    /// Their rows. Locked to share their columns.
    loose: Mutex<LooseRows>,
    origin: Box<Origin>,
}

impl DetachedZone {
    /// Returns which zone this is.
    pub fn zone(&self) -> ZoneId {
        self.zone
    }

    /// Returns how many entities it holds.
    pub fn len(&self) -> usize {
        self.people.len()
    }

    /// Returns whether it holds no entity.
    pub fn is_empty(&self) -> bool {
        self.people.is_empty()
    }

    /// Returns its entities, each with the identity a save knows it by.
    pub fn entities(&self) -> impl Iterator<Item = (EntityId, PersistentId)> + '_ {
        self.people.iter().copied()
    }

    /// Returns its entities as its world has them asleep.
    pub(crate) fn sleepers(&self) -> Sleepers {
        let entities = self.people.iter().map(|(entity, _)| *entity);
        Sleepers {
            number: self.number,
            entities: entities.collect(),
        }
    }

    /// Returns a world of its entities alone, under the ids they had, for any thread to read.
    ///
    /// No value is copied: the world shares the columns of this zone.
    pub fn to_world(&self) -> WorldPhoto {
        let origin = &self.origin;
        let mut storage = StorageManager::new(origin.registry.photo());
        let mut placed = HashMap::new();
        let mut loose = self.loose.lock_recovered();
        for (page_id, page) in &mut loose.pages {
            placed.insert(*page_id, (storage.put_page(page.photo()), 0));
        }
        let mut living = Vec::with_capacity(loose.rows.len());
        for (entity, rows) in &loose.rows {
            let rows = rows.moved(|page_id| placed[&page_id]);
            for (domain, _) in rows.iter() {
                storage.domain_bitsets[domain.index()].set(entity.index);
            }
            living.push((*entity, rows));
        }
        let mut identity = IdentityCell::seeded(0);
        identity.get_mut().bind_all(&self.people);
        WorldPhoto(World {
            entities: Shared::new(EntityStore::holding(self.zone, living, origin.nowhere)),
            storage,
            domain_epochs: [origin.clock.tick.0; SemanticDomain::COUNT],
            identity,
            nowhere: origin.nowhere,
            reserver: Arc::new(EntityReserver::new()),
            instance_id: next_instance_id(),
            clock: origin.clock.clone(),
            load_catalog: Mutex::new(None),
            laid: Vec::new(),
            returned_at: Default::default(),
            departures: Default::default(),
        })
    }
}

impl std::fmt::Debug for DetachedZone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DetachedZone({:?}, {} entities)", self.zone, self.len())
    }
}

impl World {
    /// Takes every entity of `zone` out of the world at once; the active zone stays what it is.
    ///
    /// They sleep until the zone is put back in or forgotten: their ids are given to no one.
    ///
    /// # Panics
    ///
    /// With the panic of a component's own code: from its `Clone` nothing has left; from its
    /// `Drop` the zone is lost, its entities asleep for as long as the world lasts.
    pub fn take_zone_out(&mut self, zone: ZoneId) -> DetachedZone {
        let of_zone = self.entities_of_zone(zone);
        // Sorted: in the same order whatever pages hold them.
        let slots = of_zone
            .indices()
            .filter_map(|index| self.entities.get(index as usize));
        let leaving: Vec<EntityId> = slots.map(|(entity, _)| *entity).collect();
        let (rows, copies, left) = self.copy_shared_rows(zone, &leaving);

        // Nothing fails from here on but the drop of a value.
        let ids = self.identity.get_mut();
        let people = leaving
            .iter()
            .map(|&entity| (entity, ids.put_to_sleep(entity)));
        let people: Vec<_> = people.collect();
        let rows = leaving.iter().copied().zip(rows).collect();
        for holders in &mut self.storage.domain_bitsets {
            holders.subtract(&of_zone);
        }
        let number = NEXT_TAKEN.fetch_add(1, Ordering::Relaxed);
        if !people.is_empty() {
            let leaving: Arc<[EntityId]> = leaving.into();
            self.departures.note(number, Arc::clone(&leaving));
            self.entities.take_out(number, zone, leaving);
        }
        let mut pages = copies;
        for page_id in self.pages_of_zone(zone) {
            if self.storage.pages[page_id as usize].group == PageGroup::Own(zone) {
                self.note_page_changed(page_id);
                pages.insert(page_id, self.storage.take_page(page_id));
            }
        }
        let detached = DetachedZone {
            zone,
            number,
            people,
            loose: Mutex::new(LooseRows { pages, rows }),
            origin: Box::new(Origin {
                registry: self.storage.registry.photo(),
                clock: self.clock.clone(),
                nowhere: self.nowhere,
            }),
        };
        self.remove_rows(zone, left);
        detached
    }

    /// Puts a zone taken out back in as it was, every entity under the id it had.
    ///
    /// # Errors
    ///
    /// The zone, whole, with nothing changed: one of its entities sleeps no more, it was taken
    /// out of another world, the world's components changed since, or an entity here holds
    /// the identity of one of its own.
    pub fn put_zone_in(&mut self, zone: DetachedZone) -> Result<(), DetachedZone> {
        if zone.is_empty() {
            return Ok(());
        }
        let ids = self.identity.get_mut();
        let asleep = self.entities.asleep_under(zone.number);
        let fits = asleep.is_some_and(|asleep| asleep.len() == zone.len())
            && self.storage.registry.generation() == zone.origin.registry.generation()
            && zone.people.iter().all(|(_, id)| ids.entity(*id).is_none());
        if !fits {
            return Err(zone);
        }
        let loose = zone.loose.into_inner();
        let loose = loose.unwrap_or_else(std::sync::PoisonError::into_inner);
        let rows = self.land_rows(loose, Some(zone.zone));
        self.entities
            .put_in(zone.number, zone.zone, rows.into_iter());
        self.identity.get_mut().bind_all(&zone.people);
        self.departures.cancel(zone.number);
        Ok(())
    }

    /// Drops a zone taken out, and gives its ids back.
    pub fn forget_zone(&mut self, zone: DetachedZone) {
        self.let_sleepers_go(zone.number, |_| true);
        // Last: a component whose drop panics leaves the world whole.
        drop(zone);
    }

    /// Returns the entities of `zone`, by index.
    fn entities_of_zone(&self, zone: ZoneId) -> DomainBitset {
        let count = self.entities.zones().count(zone);
        let mut found = DomainBitset::new();
        if count == 0 {
            return found;
        }
        let pages: Vec<&ComponentPage> = self
            .pages_of_zone(zone)
            .map(|id| &self.storage.pages[id as usize])
            .collect();
        // Its pages alone, unless they hold more rows than the world has entities.
        if pages.iter().map(|page| page.row_count()).sum::<usize>() < self.entities.slots() {
            for page in pages {
                // Every row of a clean page of its own is live, and its own.
                let sure = page.group == PageGroup::Own(zone) && !page.has_orphans;
                let rows = page.entities.iter();
                let of_zone = rows.filter(|entity| sure || self.zone_of(**entity) == Some(zone));
                of_zone.for_each(|entity| found.set(entity.index));
            }
        }
        // One with no component is on no page.
        if found.indices().count() < count {
            let slots = self.entities.iter();
            let of_zone = slots.filter(|(entity, _)| self.zone_of(*entity) == Some(zone));
            of_zone.for_each(|(entity, _)| found.set(entity.index));
        }
        found
    }

    /// Returns the pages with a live row of `zone`.
    fn pages_of_zone(&self, zone: ZoneId) -> impl Iterator<Item = u32> + use<> {
        let pages = self.storage.pages.iter().enumerate();
        let pages = pages.filter(|(_, page)| page.zones.of(zone) > 0);
        let pages: Vec<u32> = pages.map(|(page_id, _)| page_id as u32).collect();
        pages.into_iter()
    }

    /// Copies the rows `leaving`, of `zone`, have on pages other zones share.
    ///
    /// Returns where each entity's rows are once it left, the copies by the page they are
    /// from, and the rows copied. The world is as it was, those pages' columns their own.
    fn copy_shared_rows(
        &mut self,
        zone: ZoneId,
        leaving: &[EntityId],
    ) -> (
        Vec<DomainLocations>,
        BTreeMap<u32, ComponentPage>,
        Vec<PageIndex>,
    ) {
        let mut copies: BTreeMap<u32, ComponentPage> = BTreeMap::new();
        for page_id in self.pages_of_zone(zone) {
            let page = &mut self.storage.pages[page_id as usize];
            if page.group != PageGroup::Own(zone) {
                page.make_own();
                copies.insert(page_id, page.blank(&self.storage.registry));
            }
        }
        let writer = RowWriter {
            registry: &self.storage.registry,
            observed: &self.clock.observed,
        };
        let mut left = Vec::new();
        let mut rows = Vec::with_capacity(leaving.len());
        for &entity in leaving {
            let slot = self.entities.get(entity.index as usize);
            let held = slot.and_then(|(_, held)| held.as_ref());
            let locations = held.map_or_else(DomainLocations::default, |held| held.locations);
            let mut moved = locations;
            if copies.is_empty() {
                rows.push(moved);
                continue;
            }
            for (domain, at) in locations.iter() {
                let Some(copy) = copies.get_mut(&at.page_id) else {
                    continue;
                };
                left.push(at);
                let page = &self.storage.pages[at.page_id as usize];
                let source = Some((page, at.row_index as usize));
                let row_index = writer.write(copy, entity, source, None, |_| {});
                copy.zones.gain(zone);
                let page_id = at.page_id;
                moved.insert(domain, PageIndex { page_id, row_index });
            }
            rows.push(moved);
        }
        (rows, copies, left)
    }

    /// Removes the rows `left` by entities of `zone`, out of the world already.
    fn remove_rows(&mut self, zone: ZoneId, mut left: Vec<PageIndex>) {
        for at in &left {
            self.storage.lose_row(at.page_id, Some(zone));
        }
        // The last row of a page first: what takes its place is never one to remove.
        left.sort_unstable_by_key(|at| (at.page_id, at.row_index));
        let mut rows = left.into_iter().rev();
        let removed = catch_unwind(AssertUnwindSafe(|| {
            for at in rows.by_ref() {
                self.remove_from_page(at);
            }
        }));
        if let Err(panic) = removed {
            for at in rows {
                self.orphan_row(at.page_id);
            }
            resume_unwind(panic);
        }
    }
}
