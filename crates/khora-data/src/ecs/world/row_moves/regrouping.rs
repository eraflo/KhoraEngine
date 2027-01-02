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

//! Moving the rows of a zone to the page that fits how many it has.
//!
//! See the book: concepts/ecs.md, "Pages".

use khora_core::ecs::ZoneId;

use crate::ecs::pages::page::PageIndex;
use crate::ecs::pages::page_group::PageGroup;
use crate::ecs::world::World;

impl World {
    /// Moves up to `budget` rows of the zones that grew out of the page they share, or shrank
    /// under what keeps them one of their own, and returns how many it moved.
    ///
    /// The rows keep their ticks: no observer is told of a change.
    pub(crate) fn regroup_zones(&mut self, budget: usize) -> usize {
        let mut left = budget;
        while left > 0 {
            let Some(&(page_id, zone)) = self.storage.regroup.first() else {
                break;
            };
            match self.next_regrouping(page_id, zone) {
                // Kept in line until it has none left to move: a panic finds it again.
                Some((from, to)) => left -= self.move_rows(from, to, zone, left),
                None => _ = self.storage.regroup.remove(&(page_id, zone)),
            }
        }
        budget - left
    }

    /// Returns the page some rows of `zone` are to move from, and the one they go to.
    ///
    /// `page_id` is a page of the signature. `None` once each row is where it should be.
    fn next_regrouping(&mut self, page_id: u32, zone: ZoneId) -> Option<(u32, u32)> {
        let page = &self.storage.pages[page_id as usize];
        let (domain, keys) = (page.domain, page.keys.clone());
        let storage = &mut self.storage;
        let group = PageGroup::Own(zone);
        let own = storage.find_page_of(domain, &keys, group);
        let shared = storage.find_page_of(domain, &keys, PageGroup::Shared);
        let rows =
            |page: Option<u32>| page.map_or(0, |id| storage.pages[id as usize].zones.of(zone));
        let (on_own, on_shared) = (rows(own), rows(shared));

        let Some(own) = own else {
            let from = shared.filter(|_| on_shared >= storage.zone_rows)?;
            let to = storage.find_or_create_page_of(domain, &keys, group);
            return Some((from, to));
        };
        // Counted on both pages: a group half moved goes on the way it went.
        if on_own + on_shared >= storage.fewest_rows_of_its_own().max(1) {
            return shared.filter(|_| on_shared > 0).map(|from| (from, own));
        }
        if on_own == 0 {
            // With dead rows left, compaction frees it.
            storage.mark_page_free(own);
            return None;
        }
        let to = storage.find_or_create_page_of(domain, &keys, PageGroup::Shared);
        Some((own, to))
    }

    /// Moves up to `limit` rows of `zone` from page `from` to page `to`, and returns how many.
    fn move_rows(&mut self, from: u32, to: u32, zone: ZoneId, limit: usize) -> usize {
        let domain = self.storage.pages[from as usize].domain;
        let mut moved = 0;
        for row in (0..self.storage.pages[from as usize].row_count()).rev() {
            if moved == limit {
                break;
            }
            let entity = self.storage.pages[from as usize].entities[row];
            if self.zone_of(entity) != Some(zone) || !self.is_live_row(entity, from, row) {
                continue;
            }
            let loc = PageIndex {
                page_id: from,
                row_index: row as u32,
            };
            let at = self.push_row(entity, to, Some(loc), None, |_| {});
            self.point_at(entity, domain, at);
            self.part_from_row(from, Some(zone));
            moved += 1;
        }
        debug_assert!(moved > 0, "{zone:?} has no row to move on page {from}");
        moved.max(1)
    }
}
