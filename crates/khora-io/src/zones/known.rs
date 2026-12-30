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

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::scene::SceneFile;
use khora_data::ecs::EntityDirectory;
use khora_data::scene::loading::LoadTicket;
use khora_data::scene::ZoneSheet;

use super::{ZoneRefused, ZoneStage, ZoneState};

/// The zones of a game, and the travellers it met: what a checkpoint keeps.
#[derive(Clone, Default)]
pub(crate) struct Zones {
    /// In the order opened.
    pub(super) open: Vec<OpenZone>,
    /// Those left, being opened again or not.
    pub(super) closed: BTreeMap<ZoneId, Arc<ZoneSheet>>,
    pub(super) opening: BTreeMap<ZoneId, Opening>,
    /// Every traveller the game had, dead or alive.
    pub(super) met: BTreeSet<PersistentId>,
}

impl Zones {
    /// Refuses the opening of `level` as `zone` where it is there, or kept over another level.
    pub(super) fn check(&self, zone: ZoneId, level: AssetUUID) -> Result<(), ZoneRefused> {
        let is_open = self.open.iter().any(|open| open.zone == zone);
        if is_open || self.opening.contains_key(&zone) {
            return Err(ZoneRefused::AlreadyOpen { zone });
        }
        match self.closed.get(&zone).map(|sheet| sheet.level()) {
            Some(kept) if kept != level => Err(ZoneRefused::OtherLevel { zone, kept }),
            _ => Ok(()),
        }
    }

    /// Returns whether the opening of `zone` was prepared over the sheet it has now.
    pub(super) fn is_over_its_sheet(&self, zone: ZoneId) -> bool {
        let opening = self.opening.get(&zone);
        let over = opening.and_then(|opening| opening.sheet.as_ref());
        match (over, self.closed.get(&zone)) {
            (Some(over), Some(kept)) => Arc::ptr_eq(over, kept),
            (None, None) => true,
            _ => false,
        }
    }

    pub(super) fn states(&self) -> Vec<ZoneState> {
        let closed = self.closed.iter().map(|(zone, sheet)| {
            let problem = sheet.problem();
            (*zone, sheet.level(), ZoneStage::Closed { problem })
        });
        let opening = self.opening.iter();
        let opening = opening.map(|(zone, opening)| (*zone, opening.level, ZoneStage::Opening));
        let open = self.open.iter();
        let open = open.map(|open| (open.zone, open.level, ZoneStage::Open));
        // The later stage of a zone wins: one left may be opening again.
        let states = closed.chain(opening).chain(open);
        let states: BTreeMap<ZoneId, ZoneState> = states
            .map(|(zone, level, stage)| (zone, ZoneState { zone, level, stage }))
            .collect();
        states.into_values().collect()
    }
}

/// A zone in the world.
#[derive(Clone)]
pub(super) struct OpenZone {
    pub(super) zone: ZoneId,
    pub(super) level: AssetUUID,
    /// The level's file, as the zone was opened from it: what its sheet is written against.
    pub(super) file: Arc<SceneFile>,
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
}
