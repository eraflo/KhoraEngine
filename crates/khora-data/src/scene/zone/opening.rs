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

use khora_core::ecs::{PersistentId, ReservationHold, ZoneId};
use khora_core::scene::SceneFile;

use super::level::ZoneLevel;
use super::ZoneSheet;
use crate::ecs::EntityDirectory;
use crate::scene::apply::{prepare_given, Source};
use crate::scene::component_registration::Kept;
use crate::scene::declared::described;
use crate::scene::elsewhere::{Elsewhere, SheetNames};
use crate::scene::entity_refs::named_outside;
use crate::scene::lands::{Lands, Opening};
use crate::scene::prepared::ZoneRead;
use crate::scene::record::ReportEntry;
use crate::scene::save::compose_among;
use crate::scene::session_only_read::SessionOnlyRead;
use crate::scene::ties::Ties;
use crate::scene::{
    about_what_loads, read_into, read_scene_file, LoadCatalog, LoadFailure, Prepared, SaveRecord,
    SceneRecord, StampSource,
};

/// A level to open as a zone.
#[derive(Debug, Clone, Copy)]
pub struct ZoneOpening<'o> {
    /// The zone it opens as.
    pub zone: ZoneId,
    /// The level's scene file, as it stands today.
    pub file: &'o SceneFile,
    /// What the zone kept when it was left, if it was.
    pub sheet: Option<&'o ZoneSheet>,
    /// The travellers the game ever had, dead or alive: none is brought again.
    pub had: &'o BTreeSet<PersistentId>,
    /// Who the entities outside the zone are: what a name in it is bound to.
    pub directory: &'o EntityDirectory,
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
        file,
        sheet,
        had,
        directory,
    } = opening;
    let (level, mut report) = read_level(catalog, file, zone, stamps)?;
    let had = |traveller| had.contains(&traveller);
    let (left, brought) = level.travellers().partition(|traveller| had(*traveller));

    let (record, kept, names) = match sheet {
        None => (level.without(had), Kept::Scene, SheetNames::default()),
        Some(sheet) => {
            let (sheet, names) = sheet.read().map_err(|why| {
                failed(format!("what was done in the zone cannot be read: {why}"))
            })?;
            let (of_the_zone, merging) = laid_over(&level, &sheet, stamps)?;
            let record = joined(vec![of_the_zone, level.newcomers(had)]);
            let said = std::mem::take(&mut report).into_iter().chain(merging);
            report = about_what_loads(&record, said);
            (record, Kept::Game, names)
        }
    };
    let read = ZoneRead {
        record: record.into(),
        kept,
        sleepers: sheet.map(|sheet| sheet.sleepers().clone()),
        names,
    };
    let mut prepared = prepare_among(catalog, hold, read, directory)?;
    prepared.lands = Lands::Opening(Opening {
        zone,
        brought,
        left,
    });
    Ok((prepared.built(catalog), report))
}

/// Returns what `file`, the level of `zone`, holds once `sheet` is laid over it, and what
/// reading and laying it adapted; its travellers are not brought.
///
/// # Errors
///
/// The level or a stamp cannot be read, or the sheet does not merge.
pub(in crate::scene) fn read_zone(
    catalog: &LoadCatalog,
    file: &SceneFile,
    zone: ZoneId,
    sheet: &SaveRecord,
    stamps: &dyn StampSource,
) -> Result<(SceneRecord, Vec<ReportEntry>), LoadFailure> {
    let (level, reading) = read_level(catalog, file, zone, stamps)?;
    let (record, merging) = laid_over(&level, sheet, stamps)?;
    let report = about_what_loads(&record, reading.into_iter().chain(merging));
    Ok((record, report))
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
    let elsewhere = Elsewhere::of(directory, sleepers, names);
    let ties = Ties {
        given: elsewhere.asleep_here(&read.record.entities).collect(),
        elsewhere: Some(&elsewhere),
    };
    let refused = SessionOnlyRead::Refused;
    let mut prepared = prepare_given(catalog, hold, &read.record, read.kept, ties, refused)?;
    prepared.named = elsewhere.into_named();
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

/// Returns the level `file` holds as `zone` knows it, and what reading and expanding it adapted.
fn read_level(
    catalog: &LoadCatalog,
    file: &SceneFile,
    zone: ZoneId,
    stamps: &dyn StampSource,
) -> Result<(ZoneLevel, Vec<ReportEntry>), LoadFailure> {
    let level = read_scene_file(file).map_err(|error| failed(error.to_string()))?;
    let (level, mut report) = read_into(catalog, level);
    let (level, expanding) = ZoneLevel::read(&level, zone, stamps)?;
    report.extend(expanding);
    Ok((level, report))
}

/// Returns what is of the zone in `level`, `sheet` laid over it, and what that adapted.
fn laid_over(
    level: &ZoneLevel,
    sheet: &SaveRecord,
    stamps: &dyn StampSource,
) -> Result<(SceneRecord, Vec<ReportEntry>), LoadFailure> {
    let below = level.of_the_zone();
    compose_among(&below, sheet, stamps, &named_outside(&below))
}

fn failed(message: String) -> LoadFailure {
    LoadFailure {
        message,
        report: Default::default(),
    }
}
