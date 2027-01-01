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

//! The zones of a game: what a save is given, and what a load gives back.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::scene::SceneFile;

use crate::ecs::EntityDirectory;
use crate::scene::away::{renew, take_in};
use crate::scene::{Away, HeldSections, ZoneSheet};

/// The zones a game opened, and the travellers it met.
#[derive(Debug, Clone, Default)]
pub struct GameZones {
    /// Those in the world, in the order opened.
    pub open: Vec<OpenZone>,
    /// What each zone left keeps.
    pub closed: BTreeMap<ZoneId, Arc<ZoneSheet>>,
    /// Every traveller the game had, dead or alive.
    pub met: BTreeSet<PersistentId>,
    /// Those away from the level they came from, as it had them.
    pub away: Vec<Arc<Away>>,
    /// What the game keeps outside its world.
    pub sections: HeldSections,
    /// The stamps and levels the game goes without, for the zones it opens.
    pub without: Vec<AssetUUID>,
    /// The names of the studio's directives the game needs no more; `None` for one started, not
    /// loaded, which needs none of those there are.
    pub directives: Option<BTreeSet<String>>,
}

impl GameZones {
    /// Returns everyone away from the level they came from, those of the zones left among them.
    ///
    /// The sheet of a zone left is written first when it was not: call it off the frame. One
    /// that cannot be says no one.
    pub fn who_is_away(&self) -> Vec<Arc<Away>> {
        let mut away = self.away.clone();
        let written = self
            .closed
            .values()
            .filter_map(|sheet| sheet.written().ok());
        for sheet in written {
            sheet.gone.iter().for_each(|gone| take_in(&mut away, gone));
        }
        away
    }

    /// Returns `directory` told what the zones left say: whom they draw, and what became there
    /// of those of the levels `away` came from.
    ///
    /// Call it off the frame: sheets are read.
    pub fn tell(&self, directory: EntityDirectory, away: &[Arc<Away>]) -> EntityDirectory {
        let homes: BTreeSet<ZoneId> = away.iter().filter_map(|away| away.home).collect();
        let left = homes.into_iter();
        let left = left.filter_map(|home| Some((Some(home), self.closed.get(&home)?.fates())));
        directory.also_knowing(self.drawn()).with_fates(left)
    }

    /// Returns the entities the zones left draw, whose sheets are written: none of them may
    /// have an id asleep.
    pub fn drawn(&self) -> Vec<PersistentId> {
        self.closed
            .values()
            .flat_map(|sheet| sheet.drawn())
            .collect()
    }

    /// Notes that `zone` landed: it is left no more, and those of `brought` are away.
    ///
    /// Returns what it had kept.
    pub fn note_landed(&mut self, zone: ZoneId, brought: &[Arc<Away>]) -> Option<Arc<ZoneSheet>> {
        let sheet = self.closed.remove(&zone);
        let gone = sheet.iter().flat_map(|sheet| sheet.gone());
        gone.for_each(|gone| take_in(&mut self.away, &gone));
        for newer in brought {
            renew(&mut self.away, newer);
        }
        sheet
    }
}

/// A zone in the world.
#[derive(Debug, Clone)]
pub struct OpenZone {
    /// The zone.
    pub zone: ZoneId,
    /// The level it was opened from.
    pub level: AssetUUID,
    /// The level's file, as the zone was opened from it: what its sheet is written against.
    pub file: Arc<SceneFile>,
}
