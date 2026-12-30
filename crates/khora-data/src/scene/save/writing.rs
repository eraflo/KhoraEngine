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

//! A game written whole: the game itself, and every zone it opened.

use std::collections::{BTreeSet, HashSet};

use khora_core::asset::AssetUUID;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::scene::SceneFile;

use super::game_zones::GameZones;
use super::save_file::{SaveFile, SavedZone, SheetKey};
use super::written_sheet::WrittenSheet;
use crate::ecs::World;
use crate::scene::record::ReportEntry;
use crate::scene::zone::write_zone;
use crate::scene::{expand, read_scene_file, SaveError, SceneEncoding, SceneRecord, StampSource};

/// A game to save, as it was at one moment.
#[derive(Clone, Copy)]
pub struct GameToSave<'g> {
    /// The world as it was then, its open zones in it: a photo, or a world, which is copied.
    pub world: &'g World,
    /// The level of the game itself and its file; `None` when all of it is in zones.
    pub level: Option<(AssetUUID, &'g SceneFile)>,
    /// Its zones, as they were then.
    pub zones: &'g GameZones,
}

/// Returns `game` written, its sheets with `encoding`, and what the save left out.
///
/// The sheet of a zone left is copied as it is, written first when it was not. Stamps are
/// read from `stamps`.
///
/// # Errors
///
/// The game's own level or its world cannot be read or written; [`SaveError::Zone`] for what
/// a zone holds.
pub fn write_game(
    game: GameToSave<'_>,
    encoding: &dyn SceneEncoding,
    stamps: &dyn StampSource,
) -> Result<(SceneFile, Vec<ReportEntry>), SaveError> {
    let GameToSave { world, zones, .. } = game;
    let below = match game.level {
        None => SceneRecord::default(),
        Some((_, file)) => {
            let level = read_scene_file(file);
            let level = level.map_err(SaveError::Level)?;
            expand(&level, stamps).map_err(|failure| SaveError::Base(failure.message))?
        }
    };
    let mut parts = Parts::default();
    parts.save.level = game.level.map(|(level, _)| level);
    let is_open = |zone: &ZoneId| zones.open.iter().any(|open| open.zone == *zone);
    parts.save.active = world.active_zone().filter(is_open);
    let met: BTreeSet<PersistentId> = (zones.met.iter().copied())
        .chain(world.travellers().into_iter().map(|(_, known)| known))
        .collect();
    parts.save.met = met.into_iter().collect();

    // What is of a zone is taken out: what stays is the game's own.
    let mut rest = world.another();
    let directory = rest.directory();
    for open in &zones.open {
        let zone = open.zone;
        let taken = rest.take_zone_out(zone).to_world();
        let over = (open.level, &*open.file);
        let written = write_zone(&taken, zone, over, &directory, stamps, encoding);
        let written = written.map_err(|why| SaveError::Zone { zone, why })?;
        let names = parts.add(SheetKey::Zone(zone), &written);
        parts.save.zones.push(SavedZone {
            zone,
            level: open.level,
            is_open: true,
            names,
            asleep: Vec::new(),
        });
    }
    let own = (parts.save.level, &below);
    let own = WrittenSheet::of(&rest, own, &directory, stamps, encoding)?;
    parts.save.names = parts.add(SheetKey::Game, &own);
    for (zone, sheet) in &zones.closed {
        let zone = *zone;
        let written = sheet.written();
        let written = written.map_err(|why| SaveError::Zone { zone, why })?;
        let names = parts.add(SheetKey::Zone(zone), &written);
        parts.save.zones.push(SavedZone {
            zone,
            level: sheet.level(),
            is_open: false,
            names,
            asleep: Vec::new(),
        });
    }

    let Parts {
        mut save,
        left_out,
        named,
    } = parts;
    for (saved, sheet) in save.zones[zones.open.len()..]
        .iter_mut()
        .zip(zones.closed.values())
    {
        // One no value names again needs no id: the zone brings it back under another.
        let sleepers = sheet.sleepers().entities.iter();
        let sleepers = sleepers.filter_map(|entity| directory.identity_of(*entity));
        saved.asleep = sleepers.filter(|id| named.contains(id)).collect();
        saved.asleep.sort_unstable();
    }
    Ok((save.to_file(), left_out))
}

/// What is written of a game so far.
#[derive(Default)]
struct Parts {
    save: SaveFile,
    left_out: Vec<ReportEntry>,
    /// The identity of every entity a sheet names outside it.
    named: HashSet<PersistentId>,
}

impl Parts {
    /// Takes `sheet` in as the one of `key`; returns whom it names.
    fn add(&mut self, key: SheetKey, sheet: &WrittenSheet) -> Vec<(PersistentId, PersistentId)> {
        self.save.set_sheet(key, sheet.file.clone());
        self.left_out.extend(sheet.left_out.iter().cloned());
        self.named.extend(sheet.names.values());
        sheet.names.iter().map(|(id, own)| (*id, *own)).collect()
    }
}
