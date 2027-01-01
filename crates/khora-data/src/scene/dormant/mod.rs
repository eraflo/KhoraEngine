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

//! What a game loaded without some of its stamps or levels keeps of what depended on them.
//!
//! It is put to sleep as a save is read, and woken as the next is written: a file never holds
//! a [`Dormant`]. See the book: concepts/saves.md, "When a mod is gone".

mod asleep;
mod hierarchy;
mod level_gaps;
mod needed;
mod ordering;
mod portion;
mod waking;
mod zones_left;

use std::collections::{BTreeSet, HashSet};

use khora_core::asset::AssetUUID;
use khora_core::ecs::{PersistentId, ZoneId};

use super::SceneRecord;
use crate::ecs::{Dormant, World};

pub(super) use asleep::lull;
pub(super) use hierarchy::Hierarchy;
pub(super) use level_gaps::without_gaps;
pub(super) use needed::missing_of_a_game;
pub(super) use portion::{forget_the_parent, give, put_back, retain, taken_out};
pub(super) use waking::woken;
pub(super) use zones_left::{rewrite, sheet_of, without_levels};

/// The registered name of the component of what sleeps.
const DORMANT: &str = "Dormant";

/// Some of the stamps a game goes without.
pub(super) type Needs = BTreeSet<AssetUUID>;

/// Returns who keeps what a save said of those of `place` that its level lacks: `None` for the
/// game itself.
pub(super) fn keeper_of(place: Option<ZoneId>) -> PersistentId {
    let keeper = PersistentId::named("keeper of what is missing");
    place.map_or(keeper, |zone| PersistentId::within(zone.as_id(), keeper))
}

/// Returns those of `record` that are dormant.
pub(super) fn dormant_in(record: &SceneRecord) -> HashSet<PersistentId> {
    let pages = record.pages.iter();
    let pages = pages.filter(|page| page.components.iter().any(|name| name == DORMANT));
    pages.flat_map(|page| &page.rows).copied().collect()
}

/// Returns the stamps the level of `place` was read without, as `world` was loaded.
pub(super) fn gaps_in(world: &World, place: Option<ZoneId>) -> Vec<AssetUUID> {
    let keeper = world.entity_with_id(keeper_of(place));
    let kept = keeper.and_then(|keeper| world.get::<Dormant>(keeper));
    kept.map(|kept| kept.needs.clone()).unwrap_or_default()
}
