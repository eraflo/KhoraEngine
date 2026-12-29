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
use super::laid::LaidSheet;
use super::row_copy::RowWriter;
use super::{next_instance_id, World, WorldPhoto};
use crate::ecs::bitset::DomainBitset;
use crate::ecs::domain_locations::DomainLocations;
use crate::ecs::entity_store::EntityStore;
use crate::ecs::page::PageIndex;
use crate::ecs::page_group::PageGroup;
use crate::ecs::shared::Shared;
use crate::ecs::storage::StorageManager;
use crate::ecs::{ComponentKey, ComponentPage, ComponentRegistry, SemanticDomain};

/// Source of the number of each taking out in this process.
static NEXT_TAKEN: AtomicU64 = AtomicU64::new(1);

/// One entity out of its world.
struct Person {
    entity: EntityId,
    id: PersistentId,
    /// Its rows, on the pages of the zone, each under the id the page had in the world.
    rows: DomainLocations,
}

/// What a zone keeps of the world it left, as it was then.
struct Origin {
    registry: ComponentRegistry,
    clock: WorldClock,
    /// What a reference to nothing names there.
    nowhere: Option<EntityId>,
}

/// All a zone held when it was taken out of its world, to be read, put back in, or forgotten.
///
/// Dropped without either, its ids are held back for as long as the world lasts.
#[must_use = "put it back in the world, or have the world forget it"]
pub struct DetachedZone {
    zone: ZoneId,
    /// The number its world holds its ids back under, one no other taking out has.
    number: u64,
    people: Vec<Person>,
    /// Its pages, by the id each had in the world. Locked to share their columns.
    pages: Mutex<BTreeMap<u32, ComponentPage>>,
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
        self.people.iter().map(|person| (person.entity, person.id))
    }

    /// Returns a world of its entities alone, under the ids they had, for any thread to read.
    ///
    /// No value is copied: the world shares the columns of this zone.
    pub fn to_world(&self) -> WorldPhoto {
        let origin = &self.origin;
        let mut storage = StorageManager::new(origin.registry.photo());
        let mut placed = HashMap::new();
        for (page_id, page) in self.pages.lock_recovered().iter_mut() {
            placed.insert(*page_id, storage.put_page(page.photo()));
        }
        let mut identity = IdentityCell::seeded(0);
        let ids = identity.get_mut();
        ids.reserve(self.people.len());
        let mut living = Vec::with_capacity(self.people.len());
        for person in &self.people {
            let rows = person.rows.moved(|page_id| placed[&page_id]);
            for (domain, _) in rows.iter() {
                storage.domain_bitsets[domain.index()].set(person.entity.index);
            }
            ids.bind(person.entity, person.id);
            living.push((person.entity, rows));
        }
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
    /// Their ids are held back until the zone is put back in or forgotten.
    ///
    /// # Panics
    ///
    /// With the panic of a component's own code: from its `Clone` nothing has left; from its
    /// `Drop` the zone is lost, its ids held back for as long as the world lasts.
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
        let people: Vec<Person> = (leaving.iter().zip(rows))
            .map(|(&entity, rows)| Person {
                entity,
                id: ids.take_out(entity),
                rows,
            })
            .collect();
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
            pages: Mutex::new(pages),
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
    /// The zone, whole, with nothing changed: its ids are not held back for it, it was taken
    /// out of another world, the world's components changed since, or an entity here holds
    /// the identity of one of its own.
    pub fn put_zone_in(&mut self, zone: DetachedZone) -> Result<(), DetachedZone> {
        if zone.is_empty() {
            return Ok(());
        }
        let ids = self.identity.get_mut();
        let fits = self.entities.is_out(zone.number)
            && self.storage.registry.generation() == zone.origin.registry.generation()
            && zone.people.iter().all(|one| ids.entity(one.id).is_none());
        if !fits {
            return Err(zone);
        }
        let mut pages = zone
            .pages
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut people = zone.people;

        // Every copy first, which a component's `Clone` may cut short by a panic.
        let onto = self.pages_to_join(zone.zone, &pages);
        let joined = self.join_rows(&onto, &pages, &people);

        let whole: Vec<u32> = pages.keys().copied().collect();
        let whole = whole.into_iter().filter(|id| !onto.contains_key(id));
        let whole: Vec<(u32, u32)> = whole
            .filter_map(|id| Some((id, self.storage.put_page(pages.remove(&id)?))))
            .collect();
        for person in &mut people {
            person.rows = person.rows.moved(|page_id| {
                let at = whole.binary_search_by_key(&page_id, |(had, _)| *had);
                at.map_or(page_id, |at| whole[at].1)
            });
        }
        for (n, domain, at) in joined {
            people[n].rows.insert(domain, at);
        }
        let living = people.iter().map(|one| (one.entity, one.rows));
        self.entities.put_in(zone.number, zone.zone, living);
        self.departures.cancel(zone.number);
        self.note_returned(zone.zone, &people, &whole, !onto.is_empty());
        // Last, with the pages joined to others: a value whose drop panics leaves all in place.
        drop(pages);
        Ok(())
    }

    /// Drops a zone taken out, and gives its ids back.
    pub fn forget_zone(&mut self, zone: DetachedZone) {
        if self.entities.is_out(zone.number) {
            let laid = self.laid.iter().map(LaidSheet::entities);
            self.entities.forget_out(zone.number, laid);
            let ids = self.identity.get_mut();
            for (entity, id) in zone.entities() {
                ids.free(entity, id);
            }
        }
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

    /// Returns, for each of `pages` whose rows are to join a page of `zone` already here, which.
    fn pages_to_join(
        &self,
        zone: ZoneId,
        pages: &BTreeMap<u32, ComponentPage>,
    ) -> BTreeMap<u32, u32> {
        let own = PageGroup::Own(zone);
        let joined = pages.iter().filter_map(|(id, page)| {
            let of = |group| self.storage.find_page_of(page.domain, &page.keys, group);
            let there = of(own).or_else(|| of(page.group))?;
            Some((*id, there))
        });
        joined.collect()
    }

    /// Copies the rows of `people` on the pages of `onto` to the page each is to join.
    ///
    /// Returns each row made: whose, by place in `people`, and in which domain.
    fn join_rows(
        &mut self,
        onto: &BTreeMap<u32, u32>,
        pages: &BTreeMap<u32, ComponentPage>,
        people: &[Person],
    ) -> Vec<(usize, SemanticDomain, PageIndex)> {
        let mut rows = Vec::new();
        if onto.is_empty() {
            return rows;
        }
        for (page_id, dest) in onto {
            for marker in pages[page_id].markers.keys() {
                self.storage.make_marker(*dest, *marker);
            }
        }
        let joined = catch_unwind(AssertUnwindSafe(|| {
            let storage = &mut self.storage;
            let writer = RowWriter {
                registry: &storage.registry,
                observed: &self.clock.observed,
            };
            for (n, person) in people.iter().enumerate() {
                for (domain, at) in person.rows.iter() {
                    let Some(&dest) = onto.get(&at.page_id) else {
                        continue;
                    };
                    let source = Some((&pages[&at.page_id], at.row_index as usize));
                    let page = &mut storage.pages[dest as usize];
                    let row_index = writer.write(page, person.entity, source, None, |_| {});
                    let page_id = dest;
                    rows.push((n, domain, PageIndex { page_id, row_index }));
                }
            }
        }));
        if let Err(panic) = joined {
            // The rows already there are no one's.
            for dest in onto.values() {
                self.orphan_row(*dest);
            }
            resume_unwind(panic);
        }
        rows
    }

    /// Notes `people`, back in `zone`, as entities written now.
    ///
    /// That is their identities, the domains they have a row in, and their ticks. `whole` are
    /// the pages back as they were; `joined` says whether rows went to others.
    fn note_returned(
        &mut self,
        zone: ZoneId,
        people: &[Person],
        whole: &[(u32, u32)],
        joined: bool,
    ) {
        let ids = self.identity.get_mut();
        ids.reserve(people.len());
        for person in people {
            ids.bind(person.entity, person.id);
        }
        let mut back: Vec<u32> = whole.iter().map(|(_, page_id)| *page_id).collect();
        back.sort_unstable();
        for &page_id in &back {
            let page = &self.storage.pages[page_id as usize];
            if page.has_orphans {
                self.storage.dirty_pages.push_back(page_id);
            }
            let page = &self.storage.pages[page_id as usize];
            let keys: Vec<ComponentKey> = page
                .keys
                .iter()
                .chain(page.markers.keys())
                .copied()
                .collect();
            for key in keys {
                self.stamp_column(page_id, key);
            }
            self.storage.regroup.insert((page_id, zone));
            self.note_page_changed(page_id);
        }
        for person in people {
            for (domain, at) in person.rows.iter() {
                self.storage.domain_bitsets[domain.index()].set(person.entity.index);
                if !joined || back.binary_search(&at.page_id).is_ok() {
                    continue;
                }
                self.storage.gain_row(at.page_id, Some(zone));
                self.storage.regroup.insert((at.page_id, zone));
                let page = &self.storage.pages[at.page_id as usize];
                let row = at.row_index as usize;
                let held: Vec<ComponentKey> = page
                    .keys
                    .iter()
                    .copied()
                    .chain(page.markers_of(row))
                    .collect();
                for key in held {
                    self.stamp_row(at.page_id, key, row);
                }
                self.note_page_changed(at.page_id);
            }
        }
    }
}
