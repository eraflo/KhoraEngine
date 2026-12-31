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

use std::collections::{BTreeSet, HashSet};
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
use crate::scene::dormant::{lull, Needs};
use crate::scene::elsewhere::{Elsewhere, SheetNames};
use crate::scene::entity_refs::named_outside;
use crate::scene::lands::{Lands, Opening};
use crate::scene::prepared::ZoneRead;
use crate::scene::record::ReportEntry;
use crate::scene::save::{digest_under, unfolded, wake_bodies};
use crate::scene::session_only_read::SessionOnlyRead;
use crate::scene::stamp::{is_there, missing_among, Without};
use crate::scene::ties::Ties;
use crate::scene::{
    about_what_loads, read_scene_file, Away, LevelSource, LoadCatalog, LoadFailure, Prepared,
    SaveRecord, SceneRecord, StampSource,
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
    /// The stamps to open it without: what depends on one is kept, dormant.
    pub without: &'o [AssetUUID],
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
    // One given back since it was missing is not gone without.
    let without = opening.without.iter().copied();
    let without: Needs = without.filter(|id| !is_there(*id, stamps)).collect();
    let record = read_scene_file(opening.file);
    let record =
        record.map_err(|error| LoadFailure::of_missing(opening.level, error.to_string()))?;
    let sheet = opening.sheet.map(ZoneSheet::read).transpose();
    let sheet = sheet.map_err(|why| {
        LoadFailure::new(format!("what was done in the zone cannot be read: {why}"))
    })?;
    let sheets = sheet.iter().flat_map(|(sheet, _)| &sheet.imprints);
    let linked = record.imprints.iter().chain(sheets);
    let linked: Vec<AssetUUID> = linked.map(|imprint| imprint.stamp).collect();
    let source = &Without::new(stamps, without.iter().copied());
    let opened = open(catalog, hold, opening, (record, sheet), source);
    opened.map_err(|failure| match failure.missing.is_empty() {
        true => failure,
        false => {
            let missing = missing_among(linked, stamps);
            failure.lacking(missing.difference(&without).copied())
        }
    })
}

/// Does [`prepare_zone_with`] for the level and the sheet read of `opening`.
fn open(
    catalog: &LoadCatalog,
    hold: ReservationHold,
    opening: ZoneOpening<'_>,
    (record, sheet): (SceneRecord, Option<(SaveRecord, SheetNames)>),
    stamps: &dyn StampSource,
) -> Result<(Prepared, Vec<ReportEntry>), LoadFailure> {
    let ZoneOpening {
        zone,
        level: id,
        file,
        sheet: left,
        had,
        directory,
        away,
        levels,
        without: _,
    } = opening;
    let mut levels = LevelsToday::new(catalog, levels, stamps);
    levels.give(Some(zone), id, (file, record));
    let read = levels.of(Some(zone), id)?;
    let level = &read.level;
    let mut report = read.report.clone();
    let had = |traveller| had.contains(&traveller);
    let (stayed, brought): (_, Vec<_>) =
        (level.travellers()).partition(|traveller| had(*traveller));
    let travelling = match brought.is_empty() {
        true => SceneRecord::default(),
        false => level.newcomers(had),
    };
    let party = travelling.entities.iter().copied();
    let party = Away::of(level, id, party, |_| true, stamps);
    let party = party.map_err(|error| LoadFailure::new(error.to_string()))?;

    let mut caught_up = Vec::new();
    let (mut newcomers, mut waiting) = (Vec::new(), Vec::new());
    // What a level lacks is kept as what was done in it is.
    let is_lacking = !level.gaps().is_empty();
    let sheet = sheet.or_else(|| is_lacking.then(Default::default));
    let (record, kept, names) = match sheet {
        None => (level.without(had), Kept::Scene, SheetNames::default()),
        Some((sheet, names)) => {
            let mut dead: HashSet<PersistentId> = sheet.sheet.erased.iter().copied().collect();
            let under = digest_under(&sheet, Some(&read.ground), stamps);
            let is_moved = sheet.over != Some(under);
            let below = level.of_the_place();
            let (sheet, asleep) = lull(sheet, Some(zone), (&below, level.gaps()), stamps)?;
            let (sheet, unfolding) = unfolded(&sheet, stamps)?;
            let place = Place {
                zone: Some(zone),
                below: &below,
                sheet: sheet.into_owned(),
                names: &names,
            };
            let place = place.read(away, &mut levels, directory)?;
            let is_moved = is_moved || !place.caught_up.is_empty();
            caught_up = place.caught_up;
            newcomers.extend(place.newcomers);
            waiting = place.waiting;
            let mut record = joined(vec![place.record, travelling]);
            if is_moved {
                wake_bodies(&mut record);
            }
            if !asleep.is_empty() {
                // Whoever is not there may be a part of what is missing.
                dead.extend(record.entities.iter().chain(&waiting));
                let own = left.iter().flat_map(|left| left.sleepers().entities.iter());
                let own = own.filter_map(|one| directory.identity_of(*one));
                let mut orphans: Vec<_> = own.collect();
                orphans.extend(unanswered(
                    &record,
                    |name| names.get(&name).copied(),
                    |id| directory.entity(id).is_some() || directory.knows(id),
                ));
                let mut met = HashSet::new();
                orphans.retain(|id| !dead.contains(id) && met.insert(*id));
                waiting.extend(orphans);
            }
            let said = report.into_iter().chain(unfolding).chain(place.report);
            report = about_what_loads(&record, said.chain(asleep));
            (record, Kept::Game, names)
        }
    };
    caught_up.extend(party);
    let read = ZoneRead {
        record: record.into(),
        kept,
        sleepers: left.map(|left| left.sleepers().clone()),
        waiting,
        names,
    };
    let mut prepared = prepare_among(catalog, hold, read, directory)?;
    prepared.away = caught_up;
    prepared.newcomers = newcomers;
    prepared.lands = Lands::Opening(Opening {
        zone,
        brought,
        left: stayed,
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

/// Returns those the values of `record` name outside it whom `is_there` does not know, `names`
/// saying who each is.
pub(in crate::scene) fn unanswered(
    record: &SceneRecord,
    names: impl Fn(PersistentId) -> Option<PersistentId>,
    is_there: impl Fn(PersistentId) -> bool,
) -> Vec<PersistentId> {
    let named = named_outside(record).into_iter();
    let named = named.map(|name| (name, names(name).unwrap_or(name)));
    let nobody = named.filter(|(name, one)| !is_there(*name) && !is_there(*one));
    nobody.map(|(_, one)| one).collect()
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
