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
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::scene::SceneFile;

use super::game_zones::GameZones;
use super::save_file::{SaveFile, SavedZone, SheetKey};
use super::written_sheet::WrittenSheet;
use crate::ecs::World;
use crate::scene::away::{take_in, LevelRead};
use crate::scene::dormant::gaps_in;
use crate::scene::record::ReportEntry;
use crate::scene::stamp::Without;
use crate::scene::zone::write_zone;
use crate::scene::{read_scene_file, Away, LevelSource, SaveError, SceneEncoding, StampSource};

/// A game to save, as it was at one moment.
#[derive(Clone, Copy)]
pub struct GameToSave<'g> {
    /// The world as it was then, its open zones in it: a photo, or a world, which is copied.
    pub world: &'g World,
    /// The level of the game itself and its file; `None` when all of it is in zones.
    pub level: Option<(AssetUUID, &'g SceneFile)>,
    /// Its zones, as they were then.
    pub zones: &'g GameZones,
    /// Where the studio's directives are read from.
    pub levels: &'g dyn LevelSource,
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
    let own_level = match game.level {
        None => None,
        Some((id, file)) => {
            let level = read_scene_file(file).map_err(SaveError::Level)?;
            let without = Without::new(stamps, gaps_in(world, None));
            let read = LevelRead::of((id, file), &level, None, &without);
            Some(read.map_err(|failure| SaveError::Base(failure.message))?)
        }
    };
    let mut parts = Parts::default();
    parts.save.sections = zones.sections.to_bytes()?;
    parts.save.directives = match &zones.directives {
        Some(known) => known.clone(),
        None => all_there_are(game.levels),
    };
    parts.save.level = game.level.map(|(level, _)| level);
    let is_open = |zone: &ZoneId| zones.open.iter().any(|open| open.zone == *zone);
    parts.save.active = world.active_zone().filter(is_open);
    let met: BTreeSet<PersistentId> = (zones.met.iter().copied())
        .chain(world.travellers().into_iter().map(|(_, known)| known))
        .collect();
    parts.save.met = met.into_iter().collect();
    parts.save.waiting = world.waiting();
    parts.save.waiting.sort_unstable();

    // What is of a zone is taken out: what stays is the game's own.
    let mut rest = world.another();
    let mut closed = Vec::new();
    for (zone, sheet) in &zones.closed {
        let zone = *zone;
        let written = sheet.written();
        closed.push((
            zone,
            sheet,
            written.map_err(|why| SaveError::Zone { zone, why })?,
        ));
    }
    let mut away = zones.who_is_away();
    let directory = rest.directory().also_knowing(zones.drawn());
    for open in &zones.open {
        let zone = open.zone;
        let taken = rest.take_zone_out(zone).to_world();
        let over = (open.level, &*open.file);
        let written = write_zone(&taken, zone, over, &directory, &[], stamps, encoding);
        let written = written.map_err(|why| SaveError::Zone { zone, why })?;
        parts.add_zone((zone, open.level), &written, None);
        written
            .gone
            .iter()
            .for_each(|gone| take_in(&mut away, gone));
    }
    let own = WrittenSheet::of(&rest, own_level.as_ref(), &directory, &[], stamps, encoding)?;
    parts.save.names = parts.add(SheetKey::Game, &own);
    own.gone.iter().for_each(|gone| take_in(&mut away, gone));
    for (zone, sheet, written) in closed {
        // One no value names again needs no id: the zone brings it back under another.
        // One that came elsewhere since, or waits to, is asleep there no more.
        let sleepers = world.sleepers(sheet.sleepers().number);
        let sleepers = sleepers
            .iter()
            .flat_map(|sleepers| sleepers.entities.iter());
        let sleepers = sleepers.filter_map(|entity| directory.identity_of(*entity));
        let sleepers = sleepers.collect();
        parts.add_zone((zone, sheet.level()), &written, Some(sleepers));
    }
    parts.finished(away, stamps)
}

/// Returns the name of every directive the studio gives, for a game started with them; none, which
/// is logged, when they cannot be read.
fn all_there_are(levels: &dyn LevelSource) -> BTreeSet<String> {
    match levels.directives() {
        Ok(directives) => directives.names().map(str::to_owned).collect(),
        Err(why) => {
            log::warn!("a save notes none of the studio's directives: {why}");
            BTreeSet::new()
        }
    }
}

/// What is written of a game so far.
#[derive(Default)]
struct Parts {
    save: SaveFile,
    left_out: Vec<ReportEntry>,
    /// The identity of every entity a sheet names outside it.
    named: HashSet<PersistentId>,
    /// Every entity a sheet draws.
    drawn: HashSet<PersistentId>,
    /// Those of them drawn whole.
    whole: HashSet<PersistentId>,
}

impl Parts {
    /// Takes `sheet` in as the one of `key`; returns whom it names.
    fn add(&mut self, key: SheetKey, sheet: &WrittenSheet) -> Vec<(PersistentId, PersistentId)> {
        self.save.set_sheet(key, sheet.file.clone());
        self.left_out.extend(sheet.left_out.iter().cloned());
        self.named.extend(sheet.names.values());
        self.drawn.extend(&sheet.drawn);
        self.whole.extend(&sheet.whole);
        sheet.names.iter().map(|(id, own)| (*id, *own)).collect()
    }

    /// Takes in `sheet`, that of `zone` over `level`, left with `asleep` if it is not open.
    fn add_zone(
        &mut self,
        (zone, level): (ZoneId, AssetUUID),
        sheet: &WrittenSheet,
        asleep: Option<Vec<PersistentId>>,
    ) {
        let names = self.add(SheetKey::Zone(zone), sheet);
        self.save.zones.push(SavedZone {
            zone,
            level,
            is_open: asleep.is_none(),
            names,
            asleep: asleep.unwrap_or_default(),
            guests: sheet.drawn.clone(),
        });
    }

    /// Returns the file of the game, `away` being those away from their level, and what it
    /// left out.
    ///
    /// # Errors
    ///
    /// One of `away` cannot be read, or written.
    fn finished(
        self,
        away: Vec<Arc<Away>>,
        stamps: &dyn StampSource,
    ) -> Result<(SceneFile, Vec<ReportEntry>), SaveError> {
        let mut save = self.save;
        // One no sheet draws died, or is home again; a part of what is dormant waits for it.
        let waiting: HashSet<PersistentId> = save.waiting.iter().copied().collect();
        let is_kept = |id| self.drawn.contains(&id) || waiting.contains(&id);
        let away = away.iter();
        let away = away.filter_map(|away| away.retaining(is_kept));
        for away in away {
            save.away.extend(away.loosened(&self.whole, stamps)?);
        }
        let is_away = |id: &PersistentId| save.away.iter().any(|away| away.ids.contains(id));
        for saved in &mut save.zones {
            saved.asleep.retain(|id| self.named.contains(id));
            saved.asleep.sort_unstable();
            saved.guests.retain(is_away);
            saved.guests.sort_unstable();
        }
        Ok((save.to_file(), self.left_out))
    }
}
