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

//! A game save: a sheet, how a running world differs from the level it started
//! from, laid over that level as it stands at load time.
//!
//! See the book: concepts/saves.md, "Loading a save: a three-way merge".

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::PersistentId;
use khora_core::scene::{SceneFile, SAVE_MAGIC_BYTES};
use serde::{Deserialize, Serialize};

use super::apply::{prepare_kept_with, prepare_shared, LoadFailure, Prepared};
use super::capture::SaveError;
use super::component_registration::Kept;
use super::declared::declarations_of;
use super::dormant::woken;
use super::elsewhere::Elsewhere;
use super::encoding::{encoding_named, EncodingError, SceneEncoding};
use super::entity_refs::{named_outside, with_named};
use super::file::{check_save_format, encoding_of, file_with, SceneFileReadError};
use super::record::ReportEntry;
use super::scene_record::{ImprintRecord, SceneRecord};
use super::sheet::{Digest, Sheet, WorldSide};
use super::stamp::{collapse_reporting, expand_reporting, StampSource};
use crate::ecs::World;

mod game_zones;
mod ground;
mod opening;
mod outline;
mod read;
mod reports;
mod save_file;
mod sections;
mod writing;
mod written_sheet;
pub use game_zones::{GameZones, OpenZone};
pub(super) use ground::{digest_under, wake_bodies, Ground};
pub use opening::{prepare_save_with, GameToOpen, SaveOpenError};
use outline::outlines;
pub use outline::Outline;
pub(crate) use read::scene_as_read;
use read::scene_as_world;
pub(super) use read::{as_held, as_read};
pub use reports::about_what_loads;
pub use save_file::{SaveFile, SavedZone, SheetKey, SAVE_ENCODING_ID};
pub use sections::{
    check_save_sections, HeldSections, SaveSection, SaveSectionRegistration, SaveSections,
    SectionUnread,
};
pub use writing::{write_game, GameToSave};
pub(super) use written_sheet::WrittenSheet;

/// What a game save holds: a sheet over the level it was taken against.
///
/// See the book: concepts/saves.md, "What a save holds".
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveRecord {
    /// The level the save was taken against; `None` for a game that has no level of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<AssetUUID>,
    /// The digest of what stood under the sheet as it was written, its stamps included.
    ///
    /// `None` when it is not known: for one captured apart from a file, or that lost some of
    /// its own as its level was missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<Digest>,
    /// How the saved world differs from it.
    #[serde(default, skip_serializing_if = "Sheet::is_left_out")]
    pub sheet: Sheet,
    /// The imprints the game made, kept as links to their stamps.
    ///
    /// The sheet lists each one's root among the entities it draws, without its
    /// components. Beside the sheet, not inside: a sheet links to nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub imprints: Vec<ImprintRecord>,
    /// What a game that lacks the stamp of one of them must know of it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outlines: Vec<Outline>,
}

/// Returns how `world` differs from `below`, the level known as `level` it started from.
///
/// `below` is the level with its imprints expanded. Those the game made are
/// written as links to their stamps, read from `stamps`.
///
/// # Errors
/// `below` cannot be read, or the world cannot be captured.
pub fn capture_save(
    world: &World,
    level: impl Into<Option<AssetUUID>>,
    below: &SceneRecord,
    stamps: &dyn StampSource,
) -> Result<SaveRecord, SaveError> {
    capture_save_reporting(world, level, below, stamps).map(|(save, _)| save)
}

/// Returns a game save as [`capture_save`] does, and what it could not write as it is.
///
/// A value only this session holds (a mesh made in code) is never saved: it is
/// reported [`NotSaved`](super::record::ReportKind::NotSaved), and the level's own, if it had one,
/// comes back at the load. An imprint whose stamp cannot be read is saved
/// whole, reported [`WrittenWhole`](super::record::ReportKind::WrittenWhole).
///
/// # Errors
/// As [`capture_save`].
pub fn capture_save_reporting(
    world: &World,
    level: impl Into<Option<AssetUUID>>,
    below: &SceneRecord,
    stamps: &dyn StampSource,
) -> Result<(SaveRecord, Vec<ReportEntry>), SaveError> {
    let captured = capture_save_among(world, level.into(), below, stamps, None)?;
    Ok((captured.save, captured.report))
}

/// A game captured: its save, and what is told beside it.
pub(super) struct Captured {
    save: SaveRecord,
    /// The entities it draws, those of an imprint among them.
    drawn: Vec<PersistentId>,
    /// Those of them no link stands for.
    whole: Vec<PersistentId>,
    report: Vec<ReportEntry>,
}

/// Returns a game save as [`capture_save_reporting`] does, the entities outside `world` that its
/// values name written as `elsewhere` knows them.
pub(super) fn capture_save_among(
    world: &World,
    level: Option<AssetUUID>,
    below: &SceneRecord,
    stamps: &dyn StampSource,
    elsewhere: Option<&Elsewhere<'_>>,
) -> Result<Captured, SaveError> {
    let outside = elsewhere.map_or_else(Vec::new, |_| named_outside(below));
    let is_nobody = |id: &PersistentId| elsewhere.is_some_and(|known| !known.knows(*id));
    let nobody = outside.iter().copied().filter(is_nobody).collect();
    let mut level_read = Cow::Borrowed(below);
    if !outside.is_empty() {
        level_read.to_mut().entities.extend(&outside);
    }
    // Read as the running world declares its components: a component only
    // redeclared since the level was saved is not a change the game made.
    // Nothing is loaded from it, so the reading's report is not needed.
    let declared = declarations_of(world);
    let read = scene_as_world(&level_read, &declared);
    let read = read.map_err(|failure| SaveError::Base(failure.message))?;
    let mut report = Vec::new();
    let mut sheet = Sheet::between_worlds(
        WorldSide::level(&read, &outside)?,
        WorldSide::playing(world, elsewhere, &mut report)?,
        &declared,
        &nobody,
    )?;
    sheet.leave_in_place(&report);
    let mut drawn_ids = sheet.drawn.entities.clone();
    let (mut drawn, unlinked) = collapse_reporting(&sheet.drawn, stamps, &report)?;
    report.extend(unlinked);
    let imprints = std::mem::take(&mut drawn.imprints);
    let outlines = outlines(&sheet, &imprints);
    sheet.drawn = drawn;
    sheet.note_redeclared(&below.declared);
    let mut save = SaveRecord {
        level,
        over: None,
        sheet,
        imprints,
        outlines,
    };
    let keepers = woken(&mut save, world, below, |id| {
        elsewhere.is_some_and(|known| known.has_awake(id))
    })?;
    drawn_ids.retain(|id| !keepers.contains(id));
    let roots: HashSet<PersistentId> = save.imprints.iter().map(|imprint| imprint.root).collect();
    let whole = save.sheet.drawn.entities.iter();
    let whole = whole.filter(|id| !roots.contains(id)).copied().collect();
    Ok(Captured {
        save,
        drawn: drawn_ids,
        whole,
        report,
    })
}

/// Returns how `now` differs from `below`, two records read among the entities
/// their values refer to.
///
/// What `left_out` says a capture could not write is no difference.
pub(super) fn sheet_between(
    below: &SceneRecord,
    now: &SceneRecord,
    left_out: &[ReportEntry],
) -> Result<Sheet, SaveError> {
    let mut sheet = sheet_without(below, now, &HashSet::new())?;
    sheet.leave_in_place(left_out);
    Ok(sheet)
}

/// Does [`sheet_between`], everything captured, no one in `now` answering to those of `nobody`.
pub(super) fn sheet_without(
    below: &SceneRecord,
    now: &SceneRecord,
    nobody: &HashSet<PersistentId>,
) -> Result<Sheet, SaveError> {
    let read = |record: &SceneRecord| {
        // Read only to compare: what reading it adapted is not reported.
        as_read(record, with_named(record), Kept::Game, &now.declared)
            .map(|(read, _)| SceneRecord {
                entities: record.entities.clone(),
                ..read
            })
            .map_err(|failure| SaveError::Base(failure.message))
    };
    let mut sheet = Sheet::between_without(&read(below)?, &read(now)?, nobody);
    sheet.note_redeclared(&below.declared);
    Ok(sheet)
}

/// Returns the world `save` describes, laid over `below`, the level as it stands today.
///
/// `below` is the level with its imprints expanded.
///
/// # Errors
/// The level or the save cannot be read, or a stamp an imprint of the save links to.
pub fn compose(
    below: &SceneRecord,
    save: &SaveRecord,
    stamps: &dyn StampSource,
) -> Result<SceneRecord, LoadFailure> {
    compose_reporting(below, save, stamps).map(|(record, _)| record)
}

/// Does [`compose`], and returns what it adapted and what the save and the level disagreed on.
///
/// # Errors
/// As [`compose`].
pub fn compose_reporting(
    below: &SceneRecord,
    save: &SaveRecord,
    stamps: &dyn StampSource,
) -> Result<(SceneRecord, Vec<ReportEntry>), LoadFailure> {
    let (sheet, said) = unfolded(save, stamps)?;
    let (record, disagreed) = sheet.read_over(below, &[])?;
    let report = about_what_loads(&record, said.into_iter().chain(disagreed));
    Ok((record, report))
}

/// Returns the sheet of `save`, the imprints it links to expanded among those it draws, and
/// what expanding them adapted.
///
/// # Errors
/// A stamp cannot be read.
pub(super) fn unfolded<'s>(
    save: &'s SaveRecord,
    stamps: &dyn StampSource,
) -> Result<(Cow<'s, Sheet>, Vec<ReportEntry>), LoadFailure> {
    if save.imprints.is_empty() {
        return Ok((Cow::Borrowed(&save.sheet), Vec::new()));
    }
    let made = SceneRecord {
        imprints: save.imprints.clone(),
        ..save.sheet.drawn.clone()
    };
    let (drawn, said) = expand_reporting(&made, stamps)?;
    let sheet = Sheet {
        drawn,
        ..save.sheet.clone()
    };
    Ok((Cow::Owned(sheet), said))
}

/// Reads and checks a composed game record against `world`, as [`prepare`](super::prepare) does.
///
/// Unlike a scene, it admits the runtime components a save keeps to resume.
///
/// # Errors
/// As [`prepare`](super::prepare).
pub fn prepare_game(
    world: &mut World,
    record: impl Into<Arc<SceneRecord>>,
) -> Result<Prepared, LoadFailure> {
    prepare_shared(world, record.into(), Kept::Game)
}

/// Does [`prepare_game`] without the world, reading `catalog` and reserving ids into `hold`.
///
/// # Errors
/// As [`prepare`](super::prepare).
pub fn prepare_game_with(
    catalog: &crate::scene::LoadCatalog,
    hold: khora_core::ecs::ReservationHold,
    record: impl Into<Arc<SceneRecord>>,
) -> Result<Prepared, LoadFailure> {
    Ok(prepare_kept_with(catalog, hold, record.into(), Kept::Game)?.built(catalog))
}

/// Returns `save` written with `encoding` behind a save header.
///
/// # Errors
/// The encoding cannot write the save.
pub fn write_save_file(
    save: &SaveRecord,
    encoding: &dyn SceneEncoding,
) -> Result<SceneFile, EncodingError> {
    file_with(SAVE_MAGIC_BYTES, encoding.id(), encoding.encode_save(save)?)
}

/// Returns the save a save file holds.
///
/// # Errors
/// The file is not a save, is of an older or newer format, names an unknown
/// encoding, or its payload does not decode.
pub fn read_save_file(file: &SceneFile) -> Result<SaveRecord, SceneFileReadError> {
    check_save_format(file)?;
    let id = encoding_of(file);
    let encoding = encoding_named(&id).ok_or(SceneFileReadError::UnknownEncoding(id))?;
    encoding
        .decode_save(&file.payload)
        .map_err(SceneFileReadError::Encoding)
}

#[cfg(test)]
mod tests;
