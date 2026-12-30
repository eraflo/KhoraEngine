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

//! The zones of a [`GameWorld`]: the levels it opens, leaves and comes back to.

use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::ZoneId;
use khora_data::scene::loading::LoadTicket;
use khora_data::scene::SaveError;
use khora_io::levels::LevelSource;
use khora_io::serialization::SerializationServiceError;
use khora_io::zones::{ZoneRefused, ZoneStage, ZoneState};

use super::GameWorld;

impl GameWorld {
    /// Sets where the levels opened as zones are read from.
    ///
    /// The engine sets those of the app's asset service on the world it runs.
    pub fn set_levels(&mut self, levels: Arc<dyn LevelSource>) {
        self.levels = Some(levels);
    }

    /// Opens `level` as a zone beside those open, as it was left if it was ever opened.
    ///
    /// It lands at a later frame's boundary, its outcome told by
    /// [`take_load_outcome`](Self::take_load_outcome); at the call, in a world no engine runs.
    ///
    /// # Errors
    ///
    /// [`ZoneRefused`] for a level open already, or without levels to read.
    pub fn open_zone(&mut self, level: AssetUUID) -> Result<LoadTicket, ZoneRefused> {
        self.open_zone_as(ZoneId::of_level(level), level)
    }

    /// Opens `level` as [`open_zone`](Self::open_zone) does, under the name `zone`.
    ///
    /// One level may be opened under several names: each keeps what was done in it.
    ///
    /// # Errors
    ///
    /// As [`open_zone`](Self::open_zone), and for a name kept for another level.
    pub fn open_zone_as(
        &mut self,
        zone: ZoneId,
        level: AssetUUID,
    ) -> Result<LoadTicket, ZoneRefused> {
        let levels = self.levels.clone().ok_or(ZoneRefused::NoLevels)?;
        let (loads, stamps) = (Arc::clone(self.loads()), self.stamps());
        let ticket = loads.open_zone(&mut self.world, zone, level, levels, stamps)?;
        self.land_if_alone();
        Ok(ticket)
    }

    /// Closes `zone`, keeping what was done in it; `false` when it is neither open nor being opened.
    ///
    /// The travellers in it stay, with all they carry.
    pub fn close_zone(&mut self, zone: ZoneId) -> bool {
        let (loads, stamps) = (Arc::clone(self.loads()), self.stamps());
        let closed = loads.close_zone(&mut self.world, zone, stamps);
        self.land_if_alone();
        closed
    }

    /// Makes `zone` the one new entities belong to, the game itself for `None`.
    ///
    /// Returns `false`, changing nothing, for a zone not open.
    pub fn set_active_zone(&mut self, zone: Option<ZoneId>) -> bool {
        let is_there = self.is_there(zone);
        if is_there {
            self.world.set_active_zone(zone);
        }
        is_there
    }

    /// Returns the zone new entities belong to; `None` when it is the game itself.
    pub fn active_zone(&self) -> Option<ZoneId> {
        self.world.active_zone()
    }

    /// Returns every zone the game opened, in the order of their names.
    pub fn zones(&self) -> Vec<ZoneState> {
        self.loads().zones().states()
    }

    /// Returns the zone `entity` belongs to; `None` when it is the game's, or dead.
    pub fn zone_of(&self, entity: EntityId) -> Option<ZoneId> {
        self.world.zone_of(entity)
    }

    /// Returns whether `entity` is of a zone left: it is back under the same id with its zone.
    pub fn is_asleep(&self, entity: EntityId) -> bool {
        self.world.is_asleep(entity)
    }

    /// Moves `entity` and all beneath it to `zone`, to the game itself for `None`.
    ///
    /// Returns `false`, moving nothing, for a dead entity, one under a parent of another
    /// zone, or a zone not open.
    pub fn move_to_zone(&mut self, entity: EntityId, zone: Option<ZoneId>) -> bool {
        self.is_there(zone) && self.world.move_to_zone(entity, zone)
    }

    /// Returns whether an entity can be of `zone`: one open, or the game.
    fn is_there(&self, zone: Option<ZoneId>) -> bool {
        let mut zones = self.zones().into_iter();
        zone.is_none_or(|zone| zones.any(|at| at.zone == zone && at.stage == ZoneStage::Open))
    }

    /// Refuses a save of a game that opened a zone: it would hold neither what is in it nor
    /// what was left in one closed.
    pub(super) fn check_one_level(&self) -> Result<(), SerializationServiceError> {
        if self.zones().is_empty() {
            Ok(())
        } else {
            Err(SerializationServiceError::SaveFailed(SaveError::Zones))
        }
    }
}
