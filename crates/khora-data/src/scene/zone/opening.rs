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

//! A level read to be opened as a zone, on any thread.

use std::collections::BTreeSet;
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::{PersistentId, ReservationHold, ZoneId};
use khora_core::scene::SceneFile;

use super::ZoneSheet;
use crate::ecs::EntityDirectory;
use crate::scene::apply::{prepare_given, Source};
use crate::scene::away::{LevelsToday, Place};
use crate::scene::component_registration::Kept;
use crate::scene::declared::described;
use crate::scene::elsewhere::{Elsewhere, SheetNames};
use crate::scene::lands::{Lands, Opening};
use crate::scene::prepared::ZoneRead;
use crate::scene::record::ReportEntry;
use crate::scene::save::unfolded;
use crate::scene::session_only_read::SessionOnlyRead;
use crate::scene::ties::Ties;
use crate::scene::{
    about_what_loads, Away, LevelSource, LoadCatalog, LoadFailure, Prepared, SceneRecord,
    StampSource,
};

/// A level to open as a zone.
#[derive(Clone, Copy)]
pub struct ZoneOpening<'o> {
    /// The zone it opens as.
    pub zone: ZoneId,
    /// The level it is opened from.
    pub level: AssetUUID,
    /// The level's scene file, as it stands today.
    pub file: &'o SceneFile,
    /// What the zone kept when it was left, if it was.
    pub sheet: Option<&'o ZoneSheet>,
    /// The travellers the game ever had, dead or alive: none is brought again.
    pub had: &'o BTreeSet<PersistentId>,
    /// Who the entities outside the zone are: what a name in it is bound to.
    pub directory: &'o EntityDirectory,
    /// Those of the game away from the level they came from, as it had them.
    pub away: &'o [Arc<Away>],
    /// Where the levels of those its sheet draws are read from.
    pub levels: &'o dyn LevelSource,
}

impl std::fmt::Debug for ZoneOpening<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZoneOpening")
            .field("zone", &self.zone)
            .field("level", &self.level)
            .field("sheet", &self.sheet)
            .field("had", &self.had)
            .field("away", &self.away)
            .finish_non_exhaustive()
    }
}

/// Prepares `opening` without the world, reading `catalog` and reserving ids into `hold`.
///
/// Committed, the load lands in its zone, its entities known within it, those asleep under
/// their ids, and its travellers are let off. Returns what reading the level and its sheet adapted too.
///
/// # Errors
///
/// The level, its sheet or a stamp cannot be read, or does not fit `catalog`.
pub fn prepare_zone_with(
    catalog: &LoadCatalog,
    hold: ReservationHold,
    opening: ZoneOpening<'_>,
    stamps: &dyn StampSource,
) -> Result<(Prepared, Vec<ReportEntry>), LoadFailure> {
    let ZoneOpening {
        zone,
        level: id,
        file,
        sheet,
        had,
        directory,
        away,
        levels,
    } = opening;
    let mut levels = LevelsToday::new(catalog, levels, stamps);
    let given = levels.give(Some(zone), id, file);
    given.map_err(|error| failed(error.to_string()))?;
    let read = levels.of(Some(zone), id)?;
    let level = &read.level;
    let mut report = read.report.clone();
    let had = |traveller| had.contains(&traveller);
    let (left, brought): (_, Vec<_>) = (level.travellers()).partition(|traveller| had(*traveller));
    let travelling = match brought.is_empty() {
        true => SceneRecord::default(),
        false => level.newcomers(had),
    };
    let party = travelling.entities.iter().copied();
    let party = Away::of(level, id, party, |_| true, stamps);
    let party = party.map_err(|error| failed(error.to_string()))?;

    let mut caught_up = Vec::new();
    let (mut newcomers, mut waiting) = (Vec::new(), Vec::new());
    let (record, kept, names) = match sheet {
        None => (level.without(had), Kept::Scene, SheetNames::default()),
        Some(sheet) => {
            let (sheet, names) = sheet.read().map_err(|why| {
                failed(format!("what was done in the zone cannot be read: {why}"))
            })?;
            let (sheet, unfolding) = unfolded(&sheet, stamps)?;
            let place = Place {
                zone: Some(zone),
                below: &level.of_the_place(),
                sheet: sheet.into_owned(),
                names: &names,
            };
            let place = place.read(away, &mut levels, directory)?;
            caught_up = place.caught_up;
            newcomers.extend(place.newcomers);
            waiting = place.waiting;
            let record = joined(vec![place.record, travelling]);
            let said = report.into_iter().chain(unfolding).chain(place.report);
            report = about_what_loads(&record, said);
            (record, Kept::Game, names)
        }
    };
    caught_up.extend(party);
    let read = ZoneRead {
        record: record.into(),
        kept,
        sleepers: sheet.map(|sheet| sheet.sleepers().clone()),
        waiting,
        names,
    };
    let mut prepared = prepare_among(catalog, hold, read, directory)?;
    prepared.away = caught_up;
    prepared.newcomers = newcomers;
    prepared.lands = Lands::Opening(Opening {
        zone,
        brought,
        left,
    });
    Ok((prepared.built(catalog), report))
}

/// Prepares the load of `read`, a zone or a game.
///
/// Those of its sleepers it brings land under the ids they sleep under, and its values name the entities of
/// `directory`.
///
/// # Errors
///
/// As [`prepare_zone_with`].
pub(in crate::scene) fn prepare_among(
    catalog: &LoadCatalog,
    hold: ReservationHold,
    read: ZoneRead,
    directory: &EntityDirectory,
) -> Result<Prepared, LoadFailure> {
    let (sleepers, names) = (read.sleepers.as_ref(), Arc::clone(&read.names));
    let waiting = read.waiting.iter().map(|id| {
        let asleep = directory.entity(*id);
        (asleep.unwrap_or_else(|| hold.reserve()), *id)
    });
    let waiting: Vec<_> = waiting.collect();
    let elsewhere = Elsewhere::of(directory, sleepers, names).with_waiting(&waiting);
    let ties = Ties {
        given: elsewhere.asleep(&read.record.entities).collect(),
        elsewhere: Some(&elsewhere),
    };
    let refused = SessionOnlyRead::Refused;
    let mut prepared = prepare_given(catalog, hold, &read.record, read.kept, ties, refused)?;
    prepared.named = elsewhere.into_named();
    prepared.waiting = waiting;
    prepared.woken = std::mem::take(&mut prepared.given);
    prepared.wakes = sleepers.map(|sleepers| sleepers.number);
    prepared.set_source(Source::Zone(read));
    Ok(prepared)
}

/// Returns the entities of all of `parts`, in that order, each as its record holds it.
///
/// A component two of them declare is as the first says.
pub(in crate::scene) fn joined(parts: Vec<SceneRecord>) -> SceneRecord {
    let mut whole = SceneRecord::default();
    let mut declared = Vec::new();
    for mut part in parts {
        whole.entities.append(&mut part.entities);
        whole.pages.append(&mut part.pages);
        declared.append(&mut part.declared);
    }
    whole.declared = described(&whole.pages, declared.iter().rev());
    whole
}

fn failed(message: String) -> LoadFailure {
    LoadFailure {
        message,
        report: Default::default(),
    }
}
