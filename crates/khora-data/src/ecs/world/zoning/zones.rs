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

//! Which zone each entity is of.

use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::ZoneId;

use crate::ecs::pages::page::PageIndex;
#[cfg(test)]
use crate::ecs::pages::page_group::PageGroup;
use crate::ecs::world::World;
use crate::ecs::SemanticDomain;

impl World {
    /// Returns the zone an entity made with no maker goes to, `None` for the game's.
    pub fn active_zone(&self) -> Option<ZoneId> {
        self.entities.active_zone()
    }

    /// Says which zone an entity made with no maker goes to, `None` for the game's.
    pub fn set_active_zone(&mut self, zone: Option<ZoneId>) {
        // Written only when it moves: the entities stay shared with a photo otherwise.
        if self.active_zone() != zone {
            self.entities.set_active_zone(zone);
        }
    }

    /// Runs `make` with `zone` the active one, and returns what it returned.
    pub(crate) fn made_in<R>(
        &mut self,
        zone: Option<ZoneId>,
        make: impl FnOnce(&mut World) -> R,
    ) -> R {
        let active = self.active_zone();
        self.set_active_zone(zone);
        let made = catch_unwind(AssertUnwindSafe(|| make(self)));
        self.set_active_zone(active);
        made.unwrap_or_else(|panic| resume_unwind(panic))
    }

    /// Returns the zone `entity` is of; `None` for one of the game's, or one not alive.
    pub fn zone_of(&self, entity: EntityId) -> Option<ZoneId> {
        self.entities.zone_of(entity)
    }

    /// Moves `entity` and all beneath it to `zone`, `None` for the game.
    ///
    /// `false`, changing nothing, when it is not alive, or under a parent of another zone.
    pub fn move_to_zone(&mut self, entity: EntityId, zone: Option<ZoneId>) -> bool {
        if !self.contains(entity) {
            return false;
        }
        let parent = self
            .get::<crate::ecs::Parent>(entity)
            .map(|parent| parent.0);
        let parent = parent.filter(|parent| self.contains(*parent));
        if parent.is_some_and(|parent| self.zone_of(parent) != zone) {
            return false;
        }
        self.bring_to_zone(entity, zone);
        true
    }

    /// Returns the zones that hold an entity, sorted, each with how many.
    pub fn zones(&self) -> impl Iterator<Item = (ZoneId, usize)> + '_ {
        self.entities.zones().iter()
    }

    /// Makes `root` and all beneath it entities of `zone`; nothing to do when `root` is one.
    pub(in crate::ecs::world) fn bring_to_zone(&mut self, root: EntityId, zone: Option<ZoneId>) {
        if self.zone_of(root) == zone {
            return;
        }
        // The root last: cut short by a panic, the move is asked again and finished.
        for entity in self.subtree_of(root).into_iter().rev() {
            self.rezone(entity, zone);
        }
    }

    /// Makes `entity` one of `zone`, its rows moved to the pages that zone writes on.
    fn rezone(&mut self, entity: EntityId, zone: Option<ZoneId>) {
        let was = self.zone_of(entity);
        if was == zone {
            return;
        }
        let rows: Vec<PageIndex> = self.rows_of(entity).collect();
        let mut placed: Vec<(SemanticDomain, PageIndex)> = Vec::with_capacity(rows.len());
        // Every copy first, which a component's `Clone` may cut short by a panic.
        let copied = catch_unwind(AssertUnwindSafe(|| {
            for from in &rows {
                let page = &self.storage.pages[from.page_id as usize];
                let (domain, keys) = (page.domain, page.keys.clone());
                let dest = self.storage.find_or_create_page(domain, &keys, zone);
                let at = if dest == from.page_id {
                    *from
                } else {
                    self.push_row(entity, dest, Some(*from), None, |_| {})
                };
                placed.push((domain, at));
            }
        }));
        if let Err(panic) = copied {
            for (from, (_, at)) in rows.iter().zip(placed) {
                if at != *from {
                    self.orphan_row(at.page_id);
                }
            }
            resume_unwind(panic);
        }

        self.entities.set_zone(entity, zone);
        for (from, (domain, at)) in rows.into_iter().zip(placed) {
            if at == from {
                self.storage.lose_row(from.page_id, was);
            } else {
                self.part_from_row(from.page_id, was);
            }
            self.point_at(entity, domain, at);
        }
    }

    /// Gives a zone a page of its own for a signature from `rows` rows of it on.
    #[cfg(test)]
    pub(crate) fn set_zone_layout(&mut self, rows: usize) {
        self.storage.zone_rows = rows;
        for (page_id, page) in self.storage.pages.iter().enumerate() {
            let groups = page.zones.zones().map(|zone| (page_id as u32, zone));
            self.storage.regroup.extend(groups);
        }
    }

    /// Returns whose rows page `page_id` holds.
    #[cfg(test)]
    pub(crate) fn page_group(&self, page_id: u32) -> PageGroup {
        self.storage.pages[page_id as usize].group
    }
}
