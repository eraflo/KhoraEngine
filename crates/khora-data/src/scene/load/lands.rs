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

//! Where a load lands: which zone each of its entities is of, and who it leaves asleep.

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ZoneId};

use crate::ecs::Sleepers;

/// Some of the entities a load brings, all of one zone: each as the load knows it.
pub(super) type Part<'e> = (Option<ZoneId>, &'e [(PersistentId, EntityId)]);

/// Where a load lands.
#[derive(Default)]
pub(in crate::scene) enum Lands {
    /// In the active zone, whole.
    #[default]
    Whole,
    /// As a zone being opened.
    Opening(Opening),
    /// As a game: each part in its zone.
    Game(GameParts),
}

impl Lands {
    /// Returns the parts `entities`, all those of the load, land as; `active` is the active zone.
    pub(super) fn parts<'e>(
        &self,
        entities: &'e [(PersistentId, EntityId)],
        active: Option<ZoneId>,
    ) -> Vec<Part<'e>> {
        let game = match self {
            Self::Whole => return vec![(active, entities)],
            Self::Opening(opening) => return vec![(Some(opening.zone), entities)],
            Self::Game(game) => game,
        };
        let mut rest = entities;
        let parts = game.counts.iter().map(|(zone, count)| {
            let (part, after) = rest.split_at((*count).min(rest.len()));
            rest = after;
            (*zone, part)
        });
        parts.collect()
    }
}

/// The zone a load opens, and its level's travellers.
pub(in crate::scene) struct Opening {
    pub(in crate::scene) zone: ZoneId,
    /// Those it brings.
    pub(in crate::scene) brought: Vec<PersistentId>,
    /// Those it does not, which the game has had.
    pub(in crate::scene) left: Vec<PersistentId>,
}

/// The parts of a game: the game itself, and its zones.
pub(in crate::scene) struct GameParts {
    /// The zone of each part, and how many entities it has, in the order the load lists them.
    pub(in crate::scene) counts: Vec<(Option<ZoneId>, usize)>,
    /// The active zone, once landed.
    pub(in crate::scene) active: Option<ZoneId>,
    /// Those of its zones left that something names, known by the identity beside each.
    pub(in crate::scene) asleep: Vec<(Sleepers, Vec<(EntityId, PersistentId)>)>,
}
