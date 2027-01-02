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

//! The rows of some entities, on pages of no world.

use std::collections::BTreeMap;

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::ZoneId;

use crate::ecs::domain_locations::DomainLocations;
use crate::ecs::pages::page_group::PageGroup;
use crate::ecs::ComponentPage;

/// The rows of some entities, on pages of no world.
///
/// A world takes them by whole pages: see `World::land_rows`.
#[derive(Default)]
pub(crate) struct LooseRows {
    /// Each page, by the id `rows` names it by.
    pub(crate) pages: BTreeMap<u32, ComponentPage>,
    /// Each entity, one with no component included, and its row in each domain.
    pub(crate) rows: Vec<(EntityId, DomainLocations)>,
}

impl LooseRows {
    /// Makes every row one of `zone`, or of none.
    ///
    /// A page has the zone for itself from `zone_rows` rows. For rows all live, of no zone yet.
    pub(crate) fn belong_to(&mut self, zone: Option<ZoneId>, zone_rows: usize) {
        let Some(zone) = zone else { return };
        for page in self.pages.values_mut() {
            let rows = page.row_count();
            page.zones.gain_many(zone, rows);
            page.group = if rows >= zone_rows {
                PageGroup::Own(zone)
            } else {
                PageGroup::Shared
            };
        }
    }
}
