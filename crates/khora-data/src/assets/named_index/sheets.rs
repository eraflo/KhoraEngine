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

//! What the photos laid on a world name, counted while they are laid.

use std::collections::HashSet;

use super::{columns_of, holders_of, names_of, summaries_of, NamedIndex, Root};
use crate::ecs::{SheetId, World};

impl NamedIndex {
    /// Counts what each photo newly laid on `world` names, and no more what one forgotten named.
    ///
    /// Read before the world's own pages: a page not written since the last
    /// refresh is still known, and is not read for the photo.
    pub(super) fn read_sheets(&mut self, world: &World) {
        let laid: HashSet<SheetId> = world.laid_sheets().map(|(sheet, _)| sheet).collect();
        let known = self.sheets.keys().copied();
        let gone: Vec<SheetId> = known.filter(|sheet| !laid.contains(sheet)).collect();
        for (sheet, photo) in world.laid_sheets() {
            if !self.sheets.contains_key(&sheet) {
                let names = self.names_in(photo);
                self.count(&names);
                self.sheets.insert(sheet, names);
            }
        }
        for sheet in gone {
            if let Some(names) = self.sheets.remove(&sheet) {
                self.uncount(&names);
            }
        }
    }

    /// Returns what the rows of `photo` name.
    fn names_in(&self, photo: &World) -> Vec<Root> {
        let own;
        // Its components may be laid out otherwise than the world's are now.
        let holders = if self.catalog == Some(photo.components().generation()) {
            &self.holders
        } else {
            own = holders_of(photo);
            &own
        };
        let mut all = Vec::new();
        for (page_id, page) in photo.storage.pages.iter().enumerate() {
            let columns = columns_of(page, holders);
            if columns.is_empty() || page.row_count() == 0 {
                continue;
            }
            let summaries = summaries_of(page, &columns);
            match self.pages.get(&page_id) {
                Some(known) if known.are_of(page, summaries.as_ref()) => {
                    all.extend_from_slice(&known.names);
                }
                _ => all.extend(names_of(photo, page_id, &columns)),
            }
        }
        all
    }
}
