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

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::{PersistentId, ReservationHold, ZoneId};
use khora_core::scene::SceneFile;

use super::game_zones::{GameZones, OpenZone};
use super::save_file::{SaveFile, SavedZone, SheetKey};
use super::{digest_under, unfolded, wake_bodies, SectionUnread};
use crate::ecs::{EntityDirectory, Sleepers};
use crate::scene::away::{renew, LevelsToday, Place, PlaceRead};
use crate::scene::component_registration::Kept;
use crate::scene::directives::direct;
use crate::scene::dormant::{lull, missing_of_a_game, sheet_of, without_levels, Needs};
use crate::scene::entity_refs::named_outside;
use crate::scene::load::elsewhere::SheetNames;
use crate::scene::load::lands::{GameParts, Lands};
use crate::scene::record::ReportEntry;
use crate::scene::stamp::{is_there, remap_record, Without};
use crate::scene::zone::{joined, kept, read_level, travellers_of, unanswered, ZoneRead};
use crate::scene::{
    about_what_loads, read_scene_file, Away, HeldSections, LevelSource, LoadCatalog, LoadFailure,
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
    /// The stamps and levels to load it without: what depends on one is kept, dormant.
    pub without: &'g [AssetUUID],
}

/// Why a scene, a zone or a saved game cannot be loaded.
#[derive(Debug, Clone, PartialEq)]
pub enum SceneLoadError {
    /// The scene, the save, or the file of the game's own level, cannot be read.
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
    /// What the game keeps outside its world cannot be read.
    Section(SectionUnread),
}

impl From<SceneFileReadError> for SceneLoadError {
    fn from(error: SceneFileReadError) -> Self {
        Self::Read(error)
    }
}

impl From<LoadFailure> for SceneLoadError {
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
) -> Result<(Prepared, Vec<ReportEntry>, GameZones), SceneLoadError> {
    let mut save = SaveFile::read(game.save).map_err(SceneLoadError::Read)?;
    let loaded = game.level.map(|(level, _)| level);
    if save.level != loaded {
        return Err(SceneLoadError::OtherLevel {
            saved: save.level,
            loaded,
        });
    }
    // One given back since it was missing is not gone without.
    let is_read = |id| {
        let mut levels = save.zones.iter();
        levels.any(|saved| saved.level == id) && read_level(game.levels, id).is_ok()
    };
    let without = game.without.iter().copied();
    let without = without.filter(|id| !is_there(*id, stamps) && !is_read(*id));
    let without: Needs = without.collect();
    let there = Without::new(stamps, without.iter().copied());
    let directed = direct(&mut save, catalog, &game, &there);
    let opened = open(catalog, hold, &save, game, &without, stamps);
    let opened = opened.map(|(prepared, said, zones)| {
        let said = directed.into_iter().chain(said).collect();
        (prepared, said, zones)
    });
    opened.map_err(|error| match error {
        SceneLoadError::Load(failure) if !failure.missing.is_empty() => {
            let missing = missing_of_a_game(&save, &game, &without, stamps);
            SceneLoadError::Load(failure.lacking(missing))
        }
        error => error,
    })
}

/// Does [`prepare_save_with`] for `save`, that of `game`, without the stamps and levels `without`.
fn open(
    catalog: &LoadCatalog,
    hold: ReservationHold,
    save: &SaveFile,
    game: GameToOpen<'_>,
    without: &Needs,
    stamps: &dyn StampSource,
) -> Result<(Prepared, Vec<ReportEntry>, GameZones), SceneLoadError> {
    let stamps = &Without::new(stamps, without.iter().copied());
    let is_missing = |level| without.contains(&level) && read_level(game.levels, level).is_err();
    let (save, left) = without_levels(save, is_missing, stamps)?;
    let mut zones = GameZones {
        met: save.met.iter().copied().collect(),
        sections: HeldSections::of_file(&save),
        without: without.iter().copied().collect(),
        directives: Some(save.directives.clone()),
        ..GameZones::default()
    };
    let mut levels = LevelsToday::new(catalog, game.levels, stamps);
    if let Some((id, file)) = game.level {
        let record = read_scene_file(file).map_err(SceneLoadError::Read)?;
        levels.give(None, id, (file, record));
    }
    // The game's own sheet and those of its zones open were written at one moment: a name is
    // the same one's in all.
    let mut names: HashMap<PersistentId, PersistentId> = save.names.iter().copied().collect();
    for saved in save.zones.iter().filter(|saved| saved.is_open) {
        let SavedZone { zone, level, .. } = *saved;
        let read = read_level(game.levels, level);
        let read = read.map_err(|failure| in_level(Some(zone), Some(level), failure));
        let (file, record) = read?;
        levels.give(Some(zone), level, (&file, record));
        names.extend(saved.names.iter().copied());
        zones.open.push(OpenZone {
            zone,
            level,
            file: Arc::new(file),
        });
    }

    let Places {
        mut parts,
        newcomers,
        mut waiting,
        mut report,
        is_lacking,
        is_moved,
        dead,
    } = read_places(&save, &mut levels, &mut zones.away)?;
    if is_lacking || !left.is_empty() {
        let orphans = orphans(&parts, &save, &names);
        waiting.extend(orphans.into_iter().filter(|id| !dead.contains(id)));
    }
    // One may lie on what another place holds, or held before it was left.
    if is_moved || !left.is_empty() {
        parts.iter_mut().for_each(|(_, record)| wake_bodies(record));
    }
    report.extend(left);

    let there = parts.iter().flat_map(|(_, record)| &record.entities);
    let there: HashSet<PersistentId> = there.copied().collect();
    let waiting: BTreeSet<_> = waiting
        .into_iter()
        .filter(|id| !there.contains(id))
        .collect();
    let mut people: Vec<_> = waiting.iter().map(|id| (hold.reserve(), *id)).collect();
    let sleepers = Sleepers::waiting(people.iter().map(|(entity, _)| *entity).collect());
    let mut asleep = vec![(sleepers, people.clone())];
    for saved in save.zones.iter().filter(|saved| !saved.is_open) {
        // One its level hangs today from one gone elsewhere came with it, or waits to.
        let own = saved.asleep.iter();
        let own = own.filter(|id| !newcomers.contains(id) && !waiting.contains(id));
        let own = own.map(|id| (hold.reserve(), *id));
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
        record: whole,
        kept: Kept::Game,
        sleepers: None,
        waiting: Vec::new(),
        names: SheetNames::default(),
    };
    let mut prepared = read.prepare(catalog, hold, &EntityDirectory::of(&people))?;
    prepared.lands = Lands::Game(GameParts {
        counts,
        active: save.active,
        asleep,
    });
    Ok((prepared.built(catalog), report, zones))
}

/// Reads the game's own part and its zones open, over their levels as they are today.
///
/// `away` is filled with those away from their level once it lands.
fn read_places(
    save: &SaveFile,
    levels: &mut LevelsToday<'_>,
    away: &mut Vec<Arc<Away>>,
) -> Result<Places, SceneLoadError> {
    let mut names = HashMap::new();
    names.insert(None, save.names.iter().copied().collect());
    let open = save.zones.iter().filter(|saved| saved.is_open);
    let open = open.map(|saved| {
        names.insert(Some(saved.zone), saved.names.iter().copied().collect());
        (Some(saved.zone), Some(saved.level))
    });
    let mut sheets = Vec::new();
    let left = save.zones.iter().filter(|saved| !saved.is_open);
    let left = left.flat_map(|saved| &saved.guests);
    let mut elsewhere: HashSet<PersistentId> = left.copied().collect();
    let mut fates = Vec::new();
    let (mut is_lacking, mut is_moved, mut dead) = (false, false, HashSet::new());
    for (zone, level) in std::iter::once((None, save.level)).chain(open) {
        let sheet = sheet_of(save, zone.map_or(SheetKey::Game, SheetKey::Zone))?;
        dead.extend(&sheet.sheet.erased);
        let today = level.map(|id| levels.of(zone, id)).transpose();
        let today = today.map_err(|failure| in_level(zone, level, failure))?;
        let ground = today.as_ref().map(|read| &read.ground);
        is_moved |= sheet.over != Some(digest_under(&sheet, ground, levels.stamps));
        let below = today.as_ref().map(|read| read.level.of_the_place());
        let gaps = today.as_ref().map_or(&[][..], |read| read.level.gaps());
        let lulled = lull(
            sheet,
            zone,
            (&below.unwrap_or_default(), gaps),
            levels.stamps,
        );
        let (sheet, asleep) = lulled.map_err(|failure| in_level(zone, level, failure))?;
        is_lacking |= !asleep.is_empty();
        let unfolded = unfolded(&sheet, levels.stamps);
        let (sheet, unfolding) = unfolded.map_err(|failure| in_level(zone, level, failure))?;
        elsewhere.extend(&sheet.drawn.entities);
        fates.push((zone, sheet.fates()));
        let said: Vec<_> = unfolding.into_iter().chain(asleep).collect();
        sheets.push((zone, today, sheet.into_owned(), said));
    }
    // Whatever a file says of one no sheet has: it left nowhere. But a part of what is missing
    // is on none, and waits for it; what a zone left lacks is told as it opens.
    let has_left = save.zones.iter().any(|saved| !saved.is_open);
    let asleep: HashSet<PersistentId> = save.waiting.iter().copied().collect();
    let is_away = |id| elsewhere.contains(&id) || is_lacking || (has_left && asleep.contains(&id));
    let still = save.away.iter();
    let still = still.filter_map(|away| away.retaining(is_away));
    away.extend(still);
    let homes: HashSet<_> = away.iter().filter_map(|away| away.home).collect();
    let left = save.zones.iter().filter(|saved| !saved.is_open);
    for saved in left.filter(|saved| homes.contains(&saved.zone)) {
        // One that cannot be read is told as its zone opens.
        if let Ok(sheet) = sheet_of(save, SheetKey::Zone(saved.zone)) {
            fates.push((Some(saved.zone), sheet.sheet.fates()));
        }
    }
    let everyone = save.away.iter().flat_map(|away| &away.ids).copied();
    let everyone: HashSet<PersistentId> = everyone.collect();
    // Gone elsewhere is not gone.
    dead.retain(|id| !everyone.contains(id));
    // One neither away nor in a sheet left to read, everything there, is no more.
    let can_come = |id| match everyone.contains(&id) {
        true => is_away(id),
        false => is_lacking || has_left,
    };
    let mut waiting = save.waiting.clone();
    waiting.retain(|id| can_come(*id));
    let hidden = everyone.iter().copied();
    waiting.extend(hidden.filter(|id| is_away(*id) && !elsewhere.contains(id)));
    let directory = EntityDirectory::default();
    let directory = directory.also_knowing(elsewhere).with_fates(fates);
    let directory = directory.with_waiting(waiting.iter().copied());

    let mut report = Vec::new();
    let mut read = Vec::new();
    for (zone, today, sheet, unfolding) in sheets {
        let level = today.as_ref().map(|read| read.id);
        let below = today.as_ref().map(|read| read.level.of_the_place());
        let place = Place {
            zone,
            below: &below.unwrap_or_default(),
            sheet,
            names: &names[&zone],
        };
        let place = place.read(away, levels, &directory);
        let mut place = place.map_err(|failure| in_level(zone, level, failure))?;
        // Reading the level and merging the save each report what they read:
        // one place adapted once, and only what the game loads.
        let said = today.iter().flat_map(|read| read.report.iter().cloned());
        let said = said
            .chain(unfolding)
            .chain(std::mem::take(&mut place.report));
        report.extend(about_what_loads(&place.record, said));
        read.push((zone, place));
    }
    is_moved |= read.iter().any(|(_, place)| !place.caught_up.is_empty());
    let newcomers = read.iter().flat_map(|(_, place)| &place.newcomers);
    let newcomers = newcomers.copied().collect();
    waiting.extend(read.iter().flat_map(|(_, place)| &place.waiting));
    Ok(Places {
        parts: held_once(read, away),
        newcomers,
        waiting,
        report,
        is_lacking,
        is_moved,
        dead,
    })
}

/// Returns those the values of `parts` and the sheets of the zones left name whom no one of the
/// game is, `names` saying who each was as `save` was written.
fn orphans(
    parts: &[Part],
    save: &SaveFile,
    names: &HashMap<PersistentId, PersistentId>,
) -> Vec<PersistentId> {
    let left = || save.zones.iter().filter(|saved| !saved.is_open);
    let there = parts.iter().flat_map(|(_, record)| &record.entities);
    let there = there.chain(left().flat_map(|saved| &saved.asleep));
    let mut there: HashSet<PersistentId> = there.copied().collect();
    let travellers = parts.iter().flat_map(|(_, record)| travellers_of(record));
    there.extend(travellers.map(|(_, name)| name));
    let mut found = Vec::new();
    for (_, record) in parts {
        found.extend(unanswered(
            record,
            |name| names.get(&name).copied(),
            |id| there.contains(&id),
        ));
    }
    let named = left().flat_map(|saved| &saved.names).map(|(_, id)| *id);
    found.extend(named.filter(|id| !there.contains(id)));
    found
}

/// The places of a game read.
struct Places {
    /// What each holds.
    parts: Vec<Part>,
    /// Those that came with one gone elsewhere, their level hanging them from it since.
    newcomers: HashSet<PersistentId>,
    /// Those that wait for one gone elsewhere, unless one of them holds them.
    waiting: Vec<PersistentId>,
    /// What reading them adapted.
    report: Vec<ReportEntry>,
    /// Whether something of them is not there for lack of its stamp.
    is_lacking: bool,
    /// Whether a sheet lies over something else than what it was written over.
    is_moved: bool,
    /// Those their sheets say are gone.
    dead: HashSet<PersistentId>,
}

/// Returns `failure` naming the `level` of `zone`; as it is for the game's own.
fn in_level(zone: Option<ZoneId>, level: Option<AssetUUID>, failure: LoadFailure) -> LoadFailure {
    match zone.and(level) {
        Some(level) => LoadFailure {
            message: format!("the level {level}: {}", failure.message),
            ..failure
        },
        None => failure,
    }
}

/// What a zone holds once read, or the game itself.
type Part = (Option<ZoneId>, SceneRecord);

/// Returns what the zone `saved` keeps, its entities something names being `sleepers`.
fn sheet_left(
    save: &SaveFile,
    saved: &SavedZone,
    sleepers: Sleepers,
) -> Result<ZoneSheet, SceneLoadError> {
    let key = SheetKey::Zone(saved.zone);
    let damaged = SceneLoadError::Read(SceneFileReadError::Damaged(Some(key)));
    let file = save.sheet(key).cloned().ok_or(damaged)?;
    let names: BTreeMap<_, _> = saved.names.iter().copied().collect();
    Ok(ZoneSheet::of_file(saved, file, names.into(), sleepers))
}

/// Returns what each of `places` holds, those caught up noted in `away`.
///
/// One a level hangs from another caught up since the save stays where it is already.
fn held_once(mut places: Vec<(Option<ZoneId>, PlaceRead)>, away: &mut Vec<Arc<Away>>) -> Vec<Part> {
    let mut held: HashSet<PersistentId> = HashSet::new();
    for (_, place) in &places {
        let own = place.record.entities.iter();
        held.extend(own.filter(|id| !place.newcomers.contains(id)));
    }
    for (_, place) in &mut places {
        let twice = place.newcomers.iter().copied();
        let twice: HashSet<_> = twice.filter(|id| !held.insert(*id)).collect();
        if !twice.is_empty() {
            place.record = kept(&place.record, |id| !twice.contains(&id));
        }
        for caught in &place.caught_up {
            let caught = caught.retaining(|id| !twice.contains(&id));
            caught.iter().for_each(|caught| renew(away, caught));
        }
    }
    let places = places.into_iter();
    places.map(|(zone, place)| (zone, place.record)).collect()
}

/// Returns everyone of a game: those of its `parts`, and `asleep`.
///
/// # Errors
///
/// One is in two places.
fn known(
    parts: &[Part],
    asleep: &[(EntityId, PersistentId)],
) -> Result<HashSet<PersistentId>, LoadFailure> {
    let living = parts.iter().flat_map(|(_, record)| &record.entities);
    let everyone = living.chain(asleep.iter().map(|(_, id)| id));
    let mut known = HashSet::new();
    for id in everyone {
        if !known.insert(*id) {
            let id = id.to_bits();
            return Err(LoadFailure::new(format!(
                "the entity {id:#x} is in two places"
            )));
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
