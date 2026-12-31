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

//! The levels a load reads, as they stand today: each of them once.

use std::collections::HashMap;
use std::rc::Rc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::ZoneId;
use khora_core::scene::SceneFile;

use crate::scene::record::ReportEntry;
use crate::scene::save::Ground;
use crate::scene::zone::{read_level, ZoneLevel};
use crate::scene::{read_into, LevelSource, LoadCatalog, LoadFailure, SceneRecord, StampSource};

/// A level read.
pub(in crate::scene) struct LevelRead {
    pub(in crate::scene) id: AssetUUID,
    pub(in crate::scene) level: ZoneLevel,
    /// What reading and expanding it adapted.
    pub(in crate::scene) report: Vec<ReportEntry>,
    /// What tells its file from another.
    pub(in crate::scene) ground: Ground,
}

impl LevelRead {
    /// Reads `record`, what `file` holds, as the level `id` of `zone`, or of the game itself.
    ///
    /// # Errors
    ///
    /// A stamp cannot be read.
    pub(in crate::scene) fn of(
        (id, file): (AssetUUID, &SceneFile),
        record: &SceneRecord,
        zone: Option<ZoneId>,
        stamps: &dyn StampSource,
    ) -> Result<Self, LoadFailure> {
        let (level, report) = ZoneLevel::read(record, zone, stamps)?;
        Ok(Self {
            id,
            level,
            report,
            ground: Ground::of(file, record),
        })
    }
}

/// The levels of a game as they stand today, by the zone each is of, read when first asked for.
pub(in crate::scene) struct LevelsToday<'l> {
    pub(super) catalog: &'l LoadCatalog,
    source: &'l dyn LevelSource,
    pub(in crate::scene) stamps: &'l dyn StampSource,
    read: HashMap<(Option<ZoneId>, AssetUUID), Result<Rc<LevelRead>, LoadFailure>>,
}

impl<'l> LevelsToday<'l> {
    /// Creates the levels `source` reads, stamps from `stamps`, for a load against `catalog`.
    pub(in crate::scene) fn new(
        catalog: &'l LoadCatalog,
        source: &'l dyn LevelSource,
        stamps: &'l dyn StampSource,
    ) -> Self {
        Self {
            catalog,
            source,
            stamps,
            read: HashMap::new(),
        }
    }

    /// Reads `record`, what `file` holds, as the level `id` of `zone`; its source is not asked for it.
    ///
    /// A stamp that cannot be read is told by [`of`](Self::of).
    pub(in crate::scene) fn give(
        &mut self,
        zone: Option<ZoneId>,
        id: AssetUUID,
        (file, record): (&SceneFile, SceneRecord),
    ) {
        let read = self.expanded(zone, id, (file, record));
        self.read.insert((zone, id), read);
    }

    /// Returns the level `id`, that of `zone` or of the game itself.
    ///
    /// # Errors
    ///
    /// The level or a stamp cannot be read; the message does not name the level.
    pub(in crate::scene) fn of(
        &mut self,
        zone: Option<ZoneId>,
        id: AssetUUID,
    ) -> Result<Rc<LevelRead>, LoadFailure> {
        if let Some(read) = self.read.get(&(zone, id)) {
            return read.clone();
        }
        let file = read_level(self.source, id);
        let read = file.and_then(|(file, record)| self.expanded(zone, id, (&file, record)));
        self.read.insert((zone, id), read.clone());
        read
    }

    fn expanded(
        &self,
        zone: Option<ZoneId>,
        id: AssetUUID,
        (file, record): (&SceneFile, SceneRecord),
    ) -> Result<Rc<LevelRead>, LoadFailure> {
        let (record, mut report) = read_into(self.catalog, record);
        let mut read = LevelRead::of((id, file), &record, zone, self.stamps)?;
        report.append(&mut read.report);
        Ok(Rc::new(LevelRead { report, ..read }))
    }
}
