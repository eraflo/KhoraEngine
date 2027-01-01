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
use khora_data::scene::saving::GameLevel;
use khora_data::scene::GameToOpen;
use khora_io::checkpoints::{CheckpointConfig, CheckpointHub};
use khora_io::game_saves::GameSaveHub;
use khora_io::levels::{LevelSource, NoLevels};
use khora_io::scene_loads::{LoadOutcome, SceneLoadHub};
use khora_io::serialization::SerializationServiceError;

use super::GameWorld;

impl GameWorld {
    /// Files this world's game loads with `loads`, the engine's scene-load hub.
    ///
    /// They are then prepared off the frame and land at a later frame's
    /// boundary. The engine sets its hub on the world it runs.
    pub fn set_scene_loads(&mut self, loads: Arc<SceneLoadHub>) {
        // What is saved and laid here is with the zones that hub opens.
        let saved = GameSaveHub::new(Arc::default());
        let saved = std::mem::replace(&mut self.saved_here, saved);
        self.saved_here = saved.with_zones(Arc::clone(loads.zones()));
        let laid = CheckpointHub::new(CheckpointConfig::default(), None);
        let laid = std::mem::replace(&mut self.laid_here, laid);
        self.laid_here = laid.with_zones(Arc::clone(loads.zones()));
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

    /// Lands everything filed, at the call: no frame runs in this world.
    pub(crate) fn land_now(&mut self) {
        let loads = Arc::clone(self.loads());
        loads.land_here(&mut self.world);
    }

    /// Replaces this world's contents with the game `save` holds, over a level, and its zones.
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
        self.load_game_over(save, Some((level, base)), &[])
    }

    /// Does [`load_game`](Self::load_game) without `missing`, stamps and levels that cannot be read.
    ///
    /// They are what the refused load said, by
    /// [`SerializationServiceError::missing`]. What depended on them is kept
    /// [`Dormant`](khora_data::ecs::Dormant), and in the next saves, and is back once a load finds
    /// them. See the book: concepts/saves.md, "When a mod is gone".
    ///
    /// # Errors
    ///
    /// As [`load_game`](Self::load_game); for what is missing and not among `missing` too.
    pub fn load_game_without(
        &mut self,
        save: &SceneFile,
        level: AssetUUID,
        base: &SceneFile,
        missing: &[AssetUUID],
    ) -> Result<LoadReport, SerializationServiceError> {
        self.load_game_over(save, Some((level, base)), missing)
    }

    /// Files the game `save` holds and its zones, to be loaded off the frame.
    ///
    /// `level` is the level of the game itself, as it is today; `None` for a game all in zones.
    /// It lands at a later frame's boundary, or leaves the world as it was if
    /// it cannot be loaded; read its outcome with
    /// [`take_load_outcome`](Self::take_load_outcome). A world no engine runs
    /// loads it at once.
    pub fn file_load_game(&mut self, save: &SceneFile, level: Option<GameLevel>) -> LoadTicket {
        self.file_load_game_without(save, level, &[])
    }

    /// Does [`file_load_game`](Self::file_load_game) without `missing`, as
    /// [`load_game_without`](Self::load_game_without) does.
    pub fn file_load_game_without(
        &mut self,
        save: &SceneFile,
        level: Option<GameLevel>,
        missing: &[AssetUUID],
    ) -> LoadTicket {
        let Some(loads) = self.loads.clone() else {
            // No engine runs this world, so no frame would land the load:
            // it is loaded at once, its outcome kept for its ticket.
            let level = level.as_ref().map(|level| (level.id, &*level.file));
            let outcome = self.load_game_over(save, level, missing);
            return self.loads_here.file_done(outcome);
        };
        let stamps = self.stamps();
        let kind = LoadKind::Game {
            save: bytes(save),
            level: level.map(|level| (level.id, bytes(&level.file))),
            levels: self.levels_read(),
            without: missing.to_vec(),
        };
        loads.file(&mut self.world, kind, stamps)
    }

    /// Has the zones opened from now on be opened without `missing`, stamps that cannot be read.
    ///
    /// They are what the refused opening said. Until another game or level takes the place of
    /// this one.
    pub fn go_without(&mut self, missing: &[AssetUUID]) {
        self.loads().go_without(missing);
    }

    /// Starts over what the game keeps outside its world: each section at its default.
    ///
    /// For a new game. What a save held of a section no build registers is forgotten too.
    pub fn reset_sections(&mut self) {
        self.loads().zones().sections().reset();
    }

    /// Returns where the levels of zones and the studio's directives are read from.
    pub(crate) fn levels_read(&self) -> Arc<dyn LevelSource> {
        self.levels.clone().unwrap_or_else(|| Arc::new(NoLevels))
    }

    /// Loads the game `save` holds over `level`, without `without`, at the call.
    pub(crate) fn load_game_over(
        &mut self,
        save: &SceneFile,
        level: Option<(AssetUUID, &SceneFile)>,
        without: &[AssetUUID],
    ) -> LoadOutcome {
        let loads = Arc::clone(self.loads());
        let (levels, stamps) = (self.levels_read(), self.stamps());
        let game = GameToOpen {
            save,
            level,
            levels: &*levels,
            without,
        };
        loads.load_game(&mut self.world, game, &*stamps)
    }

    /// Takes the outcome of the load filed as `ticket`; `None` while in flight or once taken.
    pub fn take_load_outcome(&mut self, ticket: LoadTicket) -> Option<LoadOutcome> {
        self.loads().take_outcome(ticket)
    }
}

/// Returns `file` as a load reads it.
fn bytes(file: &SceneFile) -> SceneSource {
    SceneSource::Bytes(Arc::from(file.to_bytes()))
}
