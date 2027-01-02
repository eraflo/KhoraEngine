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

//! Who left the world with a zone, kept a while: leaving is not dying.

use std::sync::Arc;

use khora_core::ecs::entity::EntityId;

use crate::ecs::world::World;

/// The entities taken out with a zone since about a frame.
#[derive(Default)]
pub(in crate::ecs::world) struct Departures(Vec<Departure>);

impl Departures {
    /// Notes that `entities`, sorted by index, left under `number`.
    pub(super) fn note(&mut self, number: u64, entities: Arc<[EntityId]>) {
        self.0.push(Departure {
            number,
            entities,
            is_aged: false,
        });
    }

    /// Forgets those that left under `number`: they are back.
    pub(super) fn cancel(&mut self, number: u64) {
        self.0.retain(|departure| departure.number != number);
    }

    fn hold(&self, entity: EntityId) -> bool {
        self.0.iter().any(|departure| {
            let entities = &departure.entities;
            let found = entities.binary_search_by_key(&entity.index, |one| one.index);
            found.is_ok_and(|at| entities[at] == entity)
        })
    }
}

/// One taking out.
struct Departure {
    number: u64,
    /// Sorted by index.
    entities: Arc<[EntityId]>,
    /// Whether a maintenance run passed since.
    is_aged: bool,
}

impl World {
    /// Returns whether `entity` left with its zone, rather than died, since the frame before.
    ///
    /// For what notices an entity gone and tells the two apart: ask on the first run it is
    /// missed at. Its id may name another entity's index already.
    pub fn left_with_its_zone(&self, entity: EntityId) -> bool {
        self.departures.hold(entity)
    }

    /// Forgets the departures a whole frame had the time to see.
    pub(crate) fn age_departures(&mut self) {
        self.departures.0.retain_mut(|departure| {
            let is_kept = !departure.is_aged;
            departure.is_aged = true;
            is_kept
        });
    }
}
