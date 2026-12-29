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

//! The saved games a [`GameWorld`] reads, at the call or off the frame.

use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::scene::SceneFile;
use khora_data::scene::loading::{LoadKind, LoadTicket, SceneSource};
use khora_data::scene::record::LoadReport;
use khora_io::scene_loads::{LoadOutcome, SceneLoadHub};
use khora_io::serialization::SerializationServiceError;

use super::GameWorld;

impl GameWorld {
    /// Files this world's game loads with `loads`, the engine's scene-load hub.
    ///
    /// They are then prepared off the frame and land at a later frame's
    /// boundary. The engine sets its hub on the world it runs.
    pub fn set_scene_loads(&mut self, loads: Arc<SceneLoadHub>) {
        self.loads = Some(loads);
    }

    /// Returns the hub this world's loads are filed with; `None` when no engine runs it.
    pub fn scene_loads(&self) -> Option<&Arc<SceneLoadHub>> {
        self.loads.as_ref()
    }

    /// Returns the engine's hub, or this world's own when no engine runs it.
    pub(super) fn loads(&self) -> &Arc<SceneLoadHub> {
        self.loads.as_ref().unwrap_or(&self.loads_here)
    }

    /// Lands what was filed in a world no engine runs: no frame would.
    pub(super) fn land_if_alone(&mut self) {
        if self.loads.is_none() {
            self.loads_here.land_here(&mut self.world);
        }
    }

    /// Replaces this world's contents with the game `save` holds, over a level.
    ///
    /// `base` holds the level, as it is today, and `level` names it: the one
    /// [`save_game`](Self::save_game) was given. Returns what the load adapted. See the book: concepts/saves.md,
    /// "Loading a save: a three-way merge".
    ///
    /// # Errors
    ///
    /// When `save` was taken against another level, or either file cannot be read
    /// or loaded; the world is then exactly as it was.
    pub fn load_game(
        &mut self,
        save: &SceneFile,
        level: AssetUUID,
        base: &SceneFile,
    ) -> Result<LoadReport, SerializationServiceError> {
        let service = self.serialization();
        // The game read is of no zone, and those of the game it replaces are forgotten.
        let active = self.world.active_zone();
        self.world.set_active_zone(None);
        let loaded = service.load_game(&mut self.world, save, level, base);
        match &loaded {
            Ok(_) => {
                let zones = Arc::clone(self.loads().zones());
                zones.forget_all(&mut self.world);
            }
            Err(_) => self.world.set_active_zone(active),
        }
        loaded
    }

    /// Files the game `save` holds, over the level `base` holds, to be loaded off the frame.
    ///
    /// `level` names the level, as for [`load_game`](Self::load_game).
    /// It lands at a later frame's boundary, or leaves the world as it was if
    /// it cannot be loaded; read its outcome with
    /// [`take_load_outcome`](Self::take_load_outcome). A world no engine runs
    /// loads it at once.
    pub fn file_load_game(
        &mut self,
        save: &SceneFile,
        level: AssetUUID,
        base: &SceneFile,
    ) -> LoadTicket {
        let Some(loads) = self.loads.clone() else {
            // No engine runs this world, so no frame would land the load:
            // it is loaded at once, its outcome kept for its ticket.
            let outcome = self.load_game(save, level, base);
            return self.loads_here.file_done(outcome);
        };
        let stamps = self.stamps();
        let kind = LoadKind::Game {
            save: SceneSource::Bytes(Arc::from(save.to_bytes())),
            level,
            base: SceneSource::Bytes(Arc::from(base.to_bytes())),
        };
        loads.file(&mut self.world, kind, stamps)
    }

    /// Takes the outcome of the load filed as `ticket`; `None` while in flight or once taken.
    pub fn take_load_outcome(&mut self, ticket: LoadTicket) -> Option<LoadOutcome> {
        self.loads().take_outcome(ticket)
    }
}
