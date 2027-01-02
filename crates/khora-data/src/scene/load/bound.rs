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

//! Whom a prepared load is bound to outside itself.

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use super::elsewhere::Named;
use crate::ecs::World;

/// The entities a load names, wakes, or leaves waiting, as the world had them.
#[derive(Default)]
pub(in crate::scene) struct Bound {
    /// Who its values name that it does not bring, as the world had them.
    pub(in crate::scene) named: Vec<Named>,
    /// Those it brings that are asleep, under the ids they sleep under.
    pub(in crate::scene) woken: Vec<EntityId>,
    /// Those of other levels it brings for the first time, their holder being there.
    pub(in crate::scene) newcomers: Vec<PersistentId>,
    /// Those it leaves asleep until the one they hang from, gone elsewhere, is there.
    pub(in crate::scene) waiting: Vec<(EntityId, PersistentId)>,
}

impl Bound {
    /// Returns whether all of them are in `world` as they were.
    pub(super) fn holds_in(&self, world: &World) -> bool {
        let are_asleep = self.woken.iter().all(|entity| world.is_asleep(*entity));
        let is_new = |id: &PersistentId| {
            let holder = world.holder_of(*id);
            holder.is_none_or(|one| self.woken.contains(&one))
        };
        let is_to_wait = |(entity, id): &(EntityId, PersistentId)| {
            let holder = world.holder_of(*id);
            holder.map_or(!world.is_asleep(*entity), |one| {
                one == *entity && world.is_asleep(one)
            })
        };
        are_asleep
            && self.newcomers.iter().all(is_new)
            && self.waiting.iter().all(is_to_wait)
            && world.are_known_as(&self.named)
    }
}
