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

//! What is known of the zones of a game, outside the world.

use std::collections::BTreeMap;
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::ZoneId;
use khora_core::scene::SceneFile;
use khora_data::ecs::EntityDirectory;
use khora_data::scene::loading::LoadTicket;
use khora_data::scene::{Away, GameZones, ZoneSheet};

use super::{ZoneRefused, ZoneStage, ZoneState};

/// The zones of a game, and the travellers it met: what a checkpoint keeps.
#[derive(Clone, Default)]
pub(crate) struct Zones {
    /// Those open, those left, being opened again or not, and the travellers met.
    pub(super) game: GameZones,
    pub(super) opening: BTreeMap<ZoneId, Opening>,
    /// Which of the games played since the engine started this is: a checkpoint may be of one
    /// before.
    pub(super) number: u64,
}

impl Zones {
    /// Refuses the opening of `level` as `zone` where it is there, or kept over another level.
    pub(super) fn check(&self, zone: ZoneId, level: AssetUUID) -> Result<(), ZoneRefused> {
        let is_open = self.game.open.iter().any(|open| open.zone == zone);
        if is_open || self.opening.contains_key(&zone) {
            return Err(ZoneRefused::AlreadyOpen { zone });
        }
        match self.game.closed.get(&zone).map(|sheet| sheet.level()) {
            Some(kept) if kept != level => Err(ZoneRefused::OtherLevel { zone, kept }),
            _ => Ok(()),
        }
    }

    /// Returns whether the opening of `zone` was prepared over the sheet it has now.
    pub(super) fn is_over_its_sheet(&self, zone: ZoneId) -> bool {
        let opening = self.opening.get(&zone);
        let over = opening.and_then(|opening| opening.sheet.as_ref());
        match (over, self.game.closed.get(&zone)) {
            (Some(over), Some(kept)) => Arc::ptr_eq(over, kept),
            (None, None) => true,
            _ => false,
        }
    }

    /// Returns whether the opening of `zone` was prepared without what the game goes without now.
    pub(super) fn is_without_the_same(&self, zone: ZoneId) -> bool {
        let opening = self.opening.get(&zone);
        opening.is_none_or(|opening| opening.without == self.game.without)
    }

    /// Takes in `openings`, but those of a zone that is there, or kept over another level.
    pub(super) fn go_on(&mut self, openings: impl IntoIterator<Item = (ZoneId, Opening)>) {
        for (zone, opening) in openings {
            if self.check(zone, opening.level).is_ok() {
                self.opening.insert(zone, opening);
            }
        }
    }

    pub(super) fn states(&self) -> Vec<ZoneState> {
        let closed = self.game.closed.iter().map(|(zone, sheet)| {
            let problem = sheet.problem();
            (*zone, sheet.level(), ZoneStage::Closed { problem })
        });
        let opening = self.opening.iter();
        let opening = opening.map(|(zone, opening)| (*zone, opening.level, ZoneStage::Opening));
        let open = self.game.open.iter();
        let open = open.map(|open| (open.zone, open.level, ZoneStage::Open));
        // The later stage of a zone wins: one left may be opening again.
        let states = closed.chain(opening).chain(open);
        let states: BTreeMap<ZoneId, ZoneState> = states
            .map(|(zone, level, stage)| (zone, ZoneState { zone, level, stage }))
            .collect();
        states.into_values().collect()
    }
}

/// A zone whose level is being read.
#[derive(Clone)]
pub(super) struct Opening {
    pub(super) ticket: LoadTicket,
    pub(super) level: AssetUUID,
    /// Who the entities of the world were as it was filed, or last turned down.
    pub(super) directory: EntityDirectory,
    /// The level's file, once read.
    pub(super) file: Option<Arc<SceneFile>>,
    /// The sheet it was then prepared over, if the zone had one.
    pub(super) sheet: Option<Arc<ZoneSheet>>,
    /// Those it then brings that are away from their level, as that level has them.
    pub(super) brought: Vec<Arc<Away>>,
    /// The stamps and levels it was last prepared without.
    pub(super) without: Vec<AssetUUID>,
}
