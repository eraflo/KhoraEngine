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

//! The travellers of a world, and letting them off a zone that comes or goes.

use std::collections::HashSet;

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ZoneId};

use crate::ecs::systems::transform_propagation::world_pose;
use crate::ecs::world::World;
use crate::ecs::{Member, Parent, Transform, Traveller};

impl World {
    /// Returns every traveller, each with the identity it is known by.
    ///
    /// See [`Traveller::id`](crate::ecs::Traveller::id).
    pub fn travellers(&self) -> Vec<(EntityId, PersistentId)> {
        let travellers = self.query::<(EntityId, &Traveller)>();
        travellers
            .filter_map(|(entity, traveller)| {
                Some((entity, traveller.id(self.persistent_id(entity)?)))
            })
            .collect()
    }

    /// Lets every traveller of `zone` off it, and returns those let off.
    ///
    /// Each one not beneath another is taken off its parent, standing in the world where it
    /// stood, and becomes the game's with all beneath it. A member let off without the root
    /// of its imprint is no member of it.
    pub fn let_travellers_off(&mut self, zone: ZoneId) -> Vec<EntityId> {
        let travellers = self.query::<(EntityId, &Traveller)>();
        let mut aboard: Vec<EntityId> = travellers.map(|(entity, _)| entity).collect();
        aboard.retain(|entity| self.zone_of(*entity) == Some(zone));
        let all: HashSet<EntityId> = aboard.iter().copied().collect();
        let above = |entity: &EntityId| self.get::<Parent>(*entity).map(|parent| parent.0);
        let is_carried = |entity: &EntityId| {
            let mut carriers = std::iter::successors(above(entity), above);
            carriers.any(|carrier| all.contains(&carrier))
        };
        let off: Vec<EntityId> = aboard
            .into_iter()
            .filter(|entity| !is_carried(entity))
            .collect();
        for traveller in &off {
            self.unhang_where_it_stands(*traveller);
            self.leave_imprints(*traveller);
            self.bring_to_zone(*traveller, None);
        }
        off
    }

    /// Takes `entity` off its parent, its own place now the one it had in the world.
    fn unhang_where_it_stands(&mut self, entity: EntityId) {
        let Some(parent) = self.get::<Parent>(entity).map(|parent| parent.0) else {
            return;
        };
        let above = world_pose(self, parent);
        let own = self.get::<Transform>(entity).copied();
        self.set_parent(entity, None);
        // One no matrix can place (its parent has no size) keeps the numbers it has.
        let place = above.zip(own);
        let place =
            place.and_then(|(above, own)| Transform::from_mat4(above * own.to_mat4(), &own));
        if let Some(place) = place {
            self.set_component(entity, place);
        }
    }

    /// Takes what is under `root`, itself included, out of the imprints whose root is not.
    fn leave_imprints(&mut self, root: EntityId) {
        let party: HashSet<EntityId> = self.subtree_of(root).into_iter().collect();
        for entity in &party {
            let member = self.get::<Member>(*entity);
            if member.is_some_and(|member| !party.contains(&member.root)) {
                // It has one: nothing is refused.
                let _ = self.remove_component::<Member>(*entity);
            }
        }
    }
}
