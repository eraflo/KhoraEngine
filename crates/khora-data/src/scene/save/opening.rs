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

//! A saved game read back: every zone it had open at once, those left asleep.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ReservationHold, ZoneId};
use khora_core::scene::SceneFile;

use super::game_zones::{GameZones, OpenZone};
use super::save_file::{SaveFile, SavedZone, SheetKey};
use super::{compose_reporting, read_save_file, SaveRecord};
use crate::ecs::{EntityDirectory, Sleepers};
use crate::scene::component_registration::Kept;
use crate::scene::elsewhere::SheetNames;
use crate::scene::entity_refs::named_outside;
use crate::scene::lands::{GameParts, Lands};
use crate::scene::prepared::ZoneRead;
use crate::scene::record::ReportEntry;
use crate::scene::stamp::remap_record;
use crate::scene::zone::{joined, prepare_among, read_zone, travellers_of};
use crate::scene::{
    about_what_loads, expand_reporting, read_scene_file, LevelSource, LoadCatalog, LoadFailure,
    Prepared, SceneFileReadError, SceneRecord, StampSource, ZoneSheet,
};

/// A saved game to load, over its levels as they are today.
#[derive(Clone, Copy)]
pub struct GameToOpen<'g> {
    /// The game's save.
    pub save: &'g SceneFile,
    /// The level of the game itself and its file; `None` when all of it is in zones.
    pub level: Option<(AssetUUID, &'g SceneFile)>,
    /// Where the levels of the zones it had open are read from.
    pub levels: &'g dyn LevelSource,
}

/// Why a saved game cannot be loaded.
#[derive(Debug, Clone, PartialEq)]
pub enum SaveOpenError {
    /// The save, or the file of the game's own level, cannot be read.
    Read(SceneFileReadError),
    /// The game was saved over another level than the one given.
    OtherLevel {
        /// The level the game was saved over; `None` when all of it is in zones.
        saved: Option<AssetUUID>,
        /// The level given to lay it over.
        loaded: Option<AssetUUID>,
    },
    /// A sheet, the level of a zone, or a stamp cannot be read or does not fit.
    Load(LoadFailure),
}

impl From<LoadFailure> for SaveOpenError {
    fn from(failure: LoadFailure) -> Self {
        Self::Load(failure)
    }
}

/// Reads and checks the game `game` holds, to land at once in the place of what a world holds.
///
/// Read against `catalog`, its ids held by `hold`, stamps from `stamps`. Returns the load,
/// what reading it adapted, and the game's zones once it lands.
///
/// # Errors
///
/// Why nothing of it can be loaded; an unreadable level or stamp is named.
pub fn prepare_save_with(
    catalog: &LoadCatalog,
    hold: ReservationHold,
    game: GameToOpen<'_>,
    stamps: &dyn StampSource,
) -> Result<(Prepared, Vec<ReportEntry>, GameZones), SaveOpenError> {
    let save = SaveFile::read(game.save).map_err(SaveOpenError::Read)?;
    let loaded = game.level.map(|(level, _)| level);
    if save.level != loaded {
        return Err(SaveOpenError::OtherLevel {
            saved: save.level,
            loaded,
        });
    }

    let mut zones = GameZones {
        met: save.met.iter().copied().collect(),
        ..GameZones::default()
    };
    let level = game.level.map(|(_, file)| file);
    let (own, mut report) = read_own(level, &sheet_of(&save, SheetKey::Game)?, stamps)?;
    let mut parts = vec![(None, own)];
    // The game's own sheet and those of its zones open were written at one moment: a name is
    // the same one's in all.
    let mut names: HashMap<PersistentId, PersistentId> = save.names.iter().copied().collect();
    for saved in save.zones.iter().filter(|saved| saved.is_open) {
        let named = |error: String| failed(format!("the level {}: {error}", saved.level));
        let file = game.levels.level(saved.level).map_err(named)?;
        let file = SceneFile::from_bytes(&file).map_err(|error| named(error.to_string()))?;
        let sheet = sheet_of(&save, SheetKey::Zone(saved.zone))?;
        let read = read_zone(catalog, &file, saved.zone, &sheet, stamps);
        let (record, adapted) = read.map_err(|failure| LoadFailure {
            message: format!("the level {}: {}", saved.level, failure.message),
            ..failure
        })?;
        report.extend(adapted);
        names.extend(saved.names.iter().copied());
        parts.push((Some(saved.zone), record));
        zones.open.push(OpenZone {
            zone: saved.zone,
            level: saved.level,
            file: Arc::new(file),
        });
    }

    let mut people = Vec::new();
    let mut asleep = Vec::new();
    for saved in save.zones.iter().filter(|saved| !saved.is_open) {
        let own = saved.asleep.iter().map(|id| (hold.reserve(), *id));
        let own: Vec<_> = own.collect();
        let sleepers = Sleepers::of(own.iter().map(|(entity, _)| *entity).collect());
        people.extend(own.iter().copied());
        zones.closed.insert(
            saved.zone,
            Arc::new(sheet_left(&save, saved, sleepers.clone())?),
        );
        asleep.push((sleepers, own));
    }
    let known = known(&parts, &people)?;
    let records = parts.iter_mut().map(|(_, record)| record);
    name_by_identity(records, &names, &known);

    let counts = parts.iter();
    let counts = counts.map(|(zone, record)| (*zone, record.entities.len()));
    let counts = counts.collect();
    let whole = joined(parts.into_iter().map(|(_, record)| record).collect());
    let read = ZoneRead {
        record: whole.into(),
        kept: Kept::Game,
        sleepers: None,
        names: SheetNames::default(),
    };
    let mut prepared = prepare_among(catalog, hold, read, &EntityDirectory::of(&people))?;
    prepared.lands = Lands::Game(GameParts {
        counts,
        active: save.active,
        asleep,
    });
    Ok((prepared.built(catalog), report, zones))
}

/// Returns the sheet of `save` that `key` names, decoded.
fn sheet_of(save: &SaveFile, key: SheetKey) -> Result<SaveRecord, SaveOpenError> {
    let damaged = SaveOpenError::Read(SceneFileReadError::Damaged(Some(key)));
    let sheet = save.sheet(key).ok_or(damaged)?;
    read_save_file(sheet).map_err(SaveOpenError::Read)
}

/// Returns what the zone `saved` keeps, its entities something names being `sleepers`.
fn sheet_left(
    save: &SaveFile,
    saved: &SavedZone,
    sleepers: Sleepers,
) -> Result<ZoneSheet, SaveOpenError> {
    let key = SheetKey::Zone(saved.zone);
    let damaged = SaveOpenError::Read(SceneFileReadError::Damaged(Some(key)));
    let file = save.sheet(key).cloned().ok_or(damaged)?;
    let names: BTreeMap<_, _> = saved.names.iter().copied().collect();
    let (zone, level) = (saved.zone, saved.level);
    Ok(ZoneSheet::of_file(
        zone,
        level,
        file,
        names.into(),
        sleepers,
    ))
}

/// Returns the game's own part: `sheet` over the level `file` holds, or over nothing, and what
/// reading and merging them adapted.
fn read_own(
    file: Option<&SceneFile>,
    sheet: &SaveRecord,
    stamps: &dyn StampSource,
) -> Result<(SceneRecord, Vec<ReportEntry>), SaveOpenError> {
    let level = match file {
        Some(file) => read_scene_file(file).map_err(SaveOpenError::Read)?,
        None => SceneRecord::default(),
    };
    let (below, expanding) = expand_reporting(&level, stamps)?;
    let (record, merging) = compose_reporting(&below, sheet, stamps)?;
    // Expanding the level and merging the save each report what they read:
    // one place adapted once, and only what the game loads.
    let report = about_what_loads(&record, expanding.into_iter().chain(merging));
    Ok((record, report))
}

/// Returns everyone of a game: those of its `parts`, and `asleep`.
///
/// # Errors
///
/// One is in two places.
fn known(
    parts: &[(Option<ZoneId>, SceneRecord)],
    asleep: &[(EntityId, PersistentId)],
) -> Result<HashSet<PersistentId>, LoadFailure> {
    let living = parts.iter().flat_map(|(_, record)| &record.entities);
    let everyone = living.chain(asleep.iter().map(|(_, id)| id));
    let mut known = HashSet::new();
    for id in everyone {
        if !known.insert(*id) {
            let id = id.to_bits();
            return Err(failed(format!("the entity {id:#x} is in two places")));
        }
    }
    Ok(known)
}

/// Has the values of `parts` name each entity of the other parts by its identity.
///
/// A sheet names a traveller by its name, whose it was `names` says; what an author wrote
/// since, by the name one of `parts` bears. `known` are the identities of everyone.
fn name_by_identity<'p>(
    parts: impl Iterator<Item = &'p mut SceneRecord>,
    names: &HashMap<PersistentId, PersistentId>,
    known: &HashSet<PersistentId>,
) {
    let mut parts: Vec<_> = parts.collect();
    let mut travellers = HashMap::new();
    for (id, name) in parts.iter().flat_map(|part| travellers_of(part)) {
        travellers.entry(name).or_insert(id);
    }
    for part in &mut parts {
        let whom = |name: PersistentId| {
            let the_one = names.get(&name).filter(|id| known.contains(id));
            let the_one =
                the_one.or_else(|| (!known.contains(&name)).then(|| travellers.get(&name))?);
            Some((name, *the_one?)).filter(|(name, id)| name != id)
        };
        let named: HashMap<_, _> = named_outside(part).into_iter().filter_map(whom).collect();
        if !named.is_empty() {
            **part = remap_record(part, &named);
        }
    }
}

fn failed(message: String) -> LoadFailure {
    LoadFailure {
        message,
        report: Default::default(),
    }
}
