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

//! What directives read of the project: its levels and stamps, today.

use std::collections::HashMap;
use std::rc::Rc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::ZoneId;

use super::onward::gone_since;
use super::Directive;
use crate::scene::away::{LevelRead, LevelsToday};
use crate::scene::{
    read_scene_file, write_scene_file, CompactEncoding, GameToOpen, LoadCatalog, SceneRecord,
    StampSource,
};

/// The levels and stamps of a game, as they stand today.
pub(super) struct Project<'g> {
    pub(super) catalog: &'g LoadCatalog,
    pub(super) stamps: &'g dyn StampSource,
    pub(super) levels: LevelsToday<'g>,
    game: &'g GameToOpen<'g>,
    /// The levels directives take an entity through, whose files are gone, by name.
    gone: HashMap<String, AssetUUID>,
}

impl<'g> Project<'g> {
    pub(super) fn new(
        catalog: &'g LoadCatalog,
        game: &'g GameToOpen<'g>,
        stamps: &'g dyn StampSource,
        directives: &[&Directive],
    ) -> Self {
        let mut levels = LevelsToday::new(catalog, game.levels, stamps);
        if let Some((id, file)) = game.level {
            // One that does not read fails the load.
            if let Ok(record) = read_scene_file(file) {
                levels.give(None, id, (file, record));
            }
        }
        Self {
            catalog,
            stamps,
            levels,
            game,
            gone: gone_since(directives, |name| game.levels.level_named(name).is_some()),
        }
    }

    /// Returns the level a directive calls `name`, one that is gone if an entity went through it.
    ///
    /// # Errors
    ///
    /// There is none.
    pub(super) fn level_named(&self, name: &str) -> Result<AssetUUID, String> {
        let level = self.game.levels.level_named(name);
        let level = level.or_else(|| self.gone.get(name).copied());
        level.ok_or_else(|| format!("no level is called `{name}`"))
    }

    /// Returns whether the file of the level `id` is gone.
    pub(super) fn is_gone(&self, id: AssetUUID) -> bool {
        self.gone.values().any(|gone| *gone == id)
    }

    /// Returns the level `id` as `place` knows it: empty for one whose file is gone.
    ///
    /// # Errors
    ///
    /// It cannot be read, or one of its stamps cannot.
    pub(super) fn level(
        &mut self,
        place: Option<ZoneId>,
        id: AssetUUID,
    ) -> Result<Rc<LevelRead>, String> {
        if self.is_gone(id) {
            let empty = SceneRecord::default();
            let file = write_scene_file(&empty, &CompactEncoding).map_err(|error| error.0)?;
            self.levels.give(place, id, (&file, empty));
        }
        let read = self.levels.of(place, id);
        read.map_err(|failure| format!("the level {id}: {}", failure.message))
    }
}
