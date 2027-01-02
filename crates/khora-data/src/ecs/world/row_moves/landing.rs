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

//! Rows of no world coming into one, by whole pages.

use std::collections::{BTreeMap, HashSet};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{ReservationHold, ZoneId};

use crate::ecs::domain_locations::DomainLocations;
use crate::ecs::pages::page_group::PageGroup;
use crate::ecs::world::World;
use crate::ecs::{ComponentKey, ComponentPage, LooseRows};

/// Where the rows of a page came to be: a page of the world, and the row the first has there.
type CameTo = (u32, u32);

impl World {
    /// Brings the entities of each of `parts` to life in the zone beside it, under the ids they
    /// have.
    ///
    /// Returns `false`, changing nothing, if `hold` holds not one of them back, but those of
    /// `given`, held back before the load.
    ///
    /// # Panics
    ///
    /// As [`land_rows`](Self::land_rows), the parts before landed.
    pub(crate) fn land_loaded(
        &mut self,
        parts: Vec<(Option<ZoneId>, LooseRows)>,
        hold: &ReservationHold,
        given: &[EntityId],
    ) -> bool {
        self.settle_reservations();
        let mut ids = parts.iter().flat_map(|(_, loose)| &loose.rows);
        if !ids.all(|(entity, _)| self.entities.is_reserved(*entity)) {
            return false;
        }
        let given: HashSet<EntityId> = given.iter().copied().collect();
        for (zone, mut loose) in parts {
            loose.belong_to(zone, self.storage.zone_rows);
            let landed = self.land_rows(loose, zone);
            self.made_in(zone, |world| world.come_to_life(landed, hold, &given));
        }
        true
    }

    /// Brings to life in the active zone the entities `landed`, each with its rows.
    fn come_to_life(
        &mut self,
        landed: Vec<(EntityId, DomainLocations)>,
        hold: &ReservationHold,
        given: &HashSet<EntityId>,
    ) {
        let ids = landed.iter().map(|(entity, _)| *entity);
        let (given, held): (Vec<_>, Vec<_>) = ids.partition(|entity| given.contains(entity));
        let mut are_alive = (given.iter()).all(|given| self.entities.commit_reserved(*given));
        are_alive &= self.commit_held(hold, &held);
        debug_assert!(are_alive, "every id was held back");
        for (entity, locations) in landed {
            if let Some(metadata) = self.entities.get_metadata_mut(entity) {
                metadata.locations = locations;
            }
        }
    }

    /// Takes `loose` in, rows of entities all of `zone`, as written now.
    ///
    /// A page goes in whole, or its rows move to the end of the one the world has for them: no
    /// value is copied, unless a photo shares it. Returns each entity's rows, which the caller
    /// brings to life with them.
    ///
    /// # Panics
    ///
    /// With the panic of a shared component's `Clone`: the world is as it was.
    pub(in crate::ecs::world) fn land_rows(
        &mut self,
        mut loose: LooseRows,
        zone: Option<ZoneId>,
    ) -> Vec<(EntityId, DomainLocations)> {
        let onto: BTreeMap<u32, u32> = (loose.pages.iter())
            .filter_map(|(id, page)| Some((*id, self.page_to_join(zone, page)?)))
            .collect();
        for (id, there) in &onto {
            self.storage.pages[*there as usize].make_own();
            if let Some(page) = loose.pages.get_mut(id) {
                page.make_own();
            }
        }

        // Nothing fails from here on.
        let came_to: BTreeMap<u32, CameTo> = (loose.pages.into_iter())
            .map(|(id, page)| {
                let came_to = match onto.get(&id) {
                    Some(there) => (*there, self.join_page(*there, page, zone)),
                    None => (self.put_whole_page(page), 0),
                };
                if let Some(zone) = zone {
                    self.storage.regroup.insert((came_to.0, zone));
                }
                self.note_page_changed(came_to.0);
                (id, came_to)
            })
            .collect();
        for (entity, locations) in &mut loose.rows {
            *locations = locations.moved(|page_id| came_to[&page_id]);
            for (domain, _) in locations.iter() {
                self.storage.domain_bitsets[domain.index()].set(entity.index);
            }
        }
        loose.rows
    }

    /// Returns the page of this world the rows of `page`, of `zone`, are to join.
    ///
    /// The zone's own first. An empty one is not worth joining: `page` takes its place.
    fn page_to_join(&self, zone: Option<ZoneId>, page: &ComponentPage) -> Option<u32> {
        let of = |group| {
            let there = self.storage.find_page_of(page.domain, &page.keys, group)?;
            (self.storage.pages[there as usize].row_count() > 0).then_some(there)
        };
        let own = zone.and_then(|zone| of(PageGroup::Own(zone)));
        own.or_else(|| of(page.group))
    }

    /// Moves the rows of `page`, of `zone`, to the end of page `there`; returns the first's row.
    fn join_page(&mut self, there: u32, page: ComponentPage, zone: Option<ZoneId>) -> u32 {
        for key in page.markers.keys() {
            self.storage.make_marker(there, *key);
        }
        let dest = &mut self.storage.pages[there as usize];
        if let Some(zone) = zone {
            dest.zones.gain_many(zone, page.zones.of(zone));
        }
        if page.has_orphans && !std::mem::replace(&mut dest.has_orphans, true) {
            self.storage.dirty_pages.push_back(there);
        }
        dest.append(page, &self.clock.observed, self.clock.tick)
    }

    /// Gives `page` a slot, in place of an empty one of its signature; returns its id.
    fn put_whole_page(&mut self, page: ComponentPage) -> u32 {
        let empty = self
            .storage
            .find_page_of(page.domain, &page.keys, page.group);
        if let Some(empty) = empty {
            let _ = self.storage.take_page(empty);
        }
        let page_id = self.storage.put_page(page);
        let page = &self.storage.pages[page_id as usize];
        if page.has_orphans {
            self.storage.dirty_pages.push_back(page_id);
        }
        let keys = page.keys.iter().chain(page.markers.keys());
        for key in keys.copied().collect::<Vec<ComponentKey>>() {
            self.stamp_column(page_id, key);
        }
        page_id
    }
}
