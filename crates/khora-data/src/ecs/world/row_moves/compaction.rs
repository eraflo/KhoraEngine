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

//! Reclaiming the dead rows left behind by migrations, within a budget.

use crate::ecs::pages::page::PageIndex;
use crate::ecs::world::World;

impl World {
    /// Drops every row of page `page_id` no live entity references (migration orphans).
    ///
    /// Removing a row reorders the page, so its domain's epoch rises when at
    /// least one row went; order-sensitive Views depend on it.
    pub(crate) fn compact_page(&mut self, page_id: u32) {
        if self.storage.pages.get(page_id as usize).is_none() {
            return;
        }

        let mut removed_any = false;
        let mut row = 0usize;
        loop {
            let len = self.storage.pages[page_id as usize].entities.len();
            if row >= len {
                break;
            }
            let entity = self.storage.pages[page_id as usize].entities[row];
            if self.is_live_row(entity, page_id, row) {
                row += 1;
            } else {
                // The swapped-in row now sits at `row`: checked next.
                self.remove_from_page(PageIndex {
                    page_id,
                    row_index: row as u32,
                });
                removed_any = true;
            }
        }
        // Only now: a component whose drop panics leaves the page marked.
        self.storage.pages[page_id as usize].has_orphans = false;

        // A drained page's slot is reused rather than growing the pages.
        if removed_any && self.storage.pages[page_id as usize].entities.is_empty() {
            self.storage.mark_page_free(page_id);
        }
    }

    /// Compacts up to `budget` dirty pages, the longest waiting first, and returns how many it processed.
    ///
    /// Pages beyond the budget stay queued; queries skip orphan rows meanwhile.
    /// See the book: concepts/ecs.md, "Maintenance is a service, not an agent".
    pub(crate) fn run_compaction(&mut self, budget: usize) -> usize {
        let mut processed = 0;
        while processed < budget {
            let Some(&page_id) = self.storage.dirty_pages.front() else {
                break;
            };
            self.compact_page(page_id);
            // Taken off once done: a pass cut short by a panic finds it again.
            self.storage.dirty_pages.pop_front();
            processed += 1;
        }
        processed
    }
}
