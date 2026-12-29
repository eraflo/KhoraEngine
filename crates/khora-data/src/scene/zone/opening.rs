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

use khora_core::ecs::{PersistentId, ReservationHold, ZoneId};
use khora_core::scene::SceneFile;

use super::level::ZoneLevel;
use super::ZoneSheet;
use crate::scene::component_registration::Kept;
use crate::scene::declared::described;
use crate::scene::prepared::Lands;
use crate::scene::record::ReportEntry;
use crate::scene::{
    about_what_loads, apply::prepare_kept_with, compose_reporting, read_into, read_scene_file,
    LoadCatalog, LoadFailure, Prepared, SceneRecord, StampSource,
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
}

/// Prepares `opening` without the world, reading `catalog` and reserving ids into `hold`.
///
/// Committed, the load lands in its zone, its entities known within it, and its travellers
/// are let off. Returns what reading the level and its sheet adapted too.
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
    } = opening;
    let level = read_scene_file(file).map_err(|error| failed(error.to_string()))?;
    let (level, mut report) = read_into(catalog, level);
    let (level, expanding) = ZoneLevel::read(&level, zone, stamps)?;
    report.extend(expanding);
    let had = |traveller| had.contains(&traveller);
    let (left, brought) = level.travellers().partition(|traveller| had(*traveller));

    let (record, kept) = match sheet {
        None => (level.without(had), Kept::Scene),
        Some(sheet) => {
            let sheet = sheet.read().map_err(|why| {
                failed(format!("what was done in the zone cannot be read: {why}"))
            })?;
            let (of_the_zone, merging) = compose_reporting(&level.of_the_zone(), &sheet, stamps)?;
            let record = joined(of_the_zone, level.newcomers(had));
            let said = std::mem::take(&mut report).into_iter().chain(merging);
            report = about_what_loads(&record, said);
            (record, Kept::Game)
        }
    };
    let mut prepared = prepare_kept_with(catalog, hold, record.into(), kept)?;
    prepared.lands = Some(Lands {
        zone,
        brought,
        left,
    });
    Ok((prepared.built(catalog), report))
}

/// Returns `zone` with the entities of `newcomers`, each as its record holds it.
fn joined(zone: SceneRecord, newcomers: SceneRecord) -> SceneRecord {
    let mut pages = zone.pages;
    pages.extend(newcomers.pages);
    let mut entities = zone.entities;
    entities.extend(newcomers.entities);
    SceneRecord {
        declared: described(&pages, newcomers.declared.iter().chain(&zone.declared)),
        entities,
        pages,
        imprints: Vec::new(),
    }
}

fn failed(message: String) -> LoadFailure {
    LoadFailure {
        message,
        report: Default::default(),
    }
}
