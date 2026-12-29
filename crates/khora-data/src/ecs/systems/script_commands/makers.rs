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

//! Which zone the entities a batch of commands makes go to.

use std::collections::HashMap;

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::ZoneId;
use khora_core::script::CommandBuffer;

use crate::ecs::World;

/// The zone each maker of a batch was of as the batch began, or as it was made in it.
///
/// What a maker that dies in the batch leaves behind goes there.
pub(super) struct Makers(HashMap<EntityId, Option<ZoneId>>);

impl Makers {
    /// Returns the makers of `buffer`, about to be applied to `world`.
    pub(super) fn of(world: &World, buffer: &CommandBuffer) -> Self {
        let makers = (0..buffer.len()).filter_map(|n| buffer.maker_of(n));
        Self(makers.map(|maker| (maker, world.zone_of(maker))).collect())
    }

    /// Returns the zone what `maker` makes now goes to: its own when it has one, else the
    /// active one.
    pub(super) fn zone_for(&self, world: &World, maker: Option<EntityId>) -> Option<ZoneId> {
        let zone = maker.and_then(|maker| {
            if world.contains(maker) {
                world.zone_of(maker)
            } else {
                self.0.get(&maker).copied().flatten()
            }
        });
        zone.or(world.active_zone())
    }

    /// Notes the zone of `entity`, just made, if it makes others in the batch.
    pub(super) fn note_made(&mut self, world: &World, entity: EntityId) {
        if let Some(zone) = self.0.get_mut(&entity) {
            *zone = world.zone_of(entity);
        }
    }
}
