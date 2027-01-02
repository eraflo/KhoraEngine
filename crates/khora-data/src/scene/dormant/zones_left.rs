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

//! A saved game whose zones without a level are left: it goes on from outside them.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use khora_core::asset::AssetUUID;
use khora_core::ecs::{PersistentId, ZoneId};

use super::hierarchy::Hierarchy;
use super::portion::{forget_the_parent, put_back, retain, taken_out};
use super::Needs;
use crate::scene::encoding::encoding_named;
use crate::scene::entity_refs::named_in;
use crate::scene::file::encoding_of;
use crate::scene::record::{ReportEntry, ReportKind};
use crate::scene::save::{unfolded, write_save_file};
use crate::scene::sheet::PARENT;
use crate::scene::zone::travellers_of;
use crate::scene::{
    read_save_file, LoadFailure, SaveFile, SaveRecord, SceneFileReadError, SceneLoadError,
    SheetKey, StampSource,
};

/// Returns `save` with each open zone whose level `is_missing` left, and tells each.
///
/// Its travellers are let off, among the roots of the game with what hangs from them; its sheet
/// is as it was when it had none.
///
/// # Errors
///
/// The sheet of one, or a stamp the game does not go without, cannot be read.
pub(in crate::scene) fn without_levels<'s>(
    save: &'s SaveFile,
    is_missing: impl Fn(AssetUUID) -> bool,
    stamps: &dyn StampSource,
) -> Result<(Cow<'s, SaveFile>, Vec<ReportEntry>), SceneLoadError> {
    let mut left = Cow::Borrowed(save);
    let mut report = Vec::new();
    for (at, saved) in save.zones.iter().enumerate() {
        if !saved.is_open || !is_missing(saved.level) {
            continue;
        }
        let left = left.to_mut();
        let key = SheetKey::Zone(saved.zone);
        let mut sheet = sheet_of(left, key)?;
        let (party, aboard) = let_off(&mut sheet, saved.zone, saved.level, stamps)?;
        if let Some(party) = party {
            let mut own = sheet_of(left, SheetKey::Game)?;
            put_back(&mut own, party);
            // A body may lie on one of those let off.
            sheet.over = None;
            rewrite(left, SheetKey::Game, &own)?;
            rewrite(left, key, &sheet)?;
            left.names.extend(&saved.names);
            left.names.sort_unstable();
            left.names.dedup();
        }
        let zone = &mut left.zones[at];
        zone.is_open = false;
        zone.guests.retain(|id| !aboard.contains(id));
        let named = named_in(&sheet.sheet).into_iter();
        zone.names
            .extend(named.filter(|id| aboard.contains(id)).map(|id| (id, id)));
        let reason = format!(
            "the zone {:#x} is left, its level {} is missing",
            saved.zone.as_id().to_bits(),
            saved.level
        );
        report.push(ReportEntry {
            entity: None,
            component: None,
            path: String::new(),
            kind: ReportKind::NotLoaded { reason },
        });
    }
    if let Cow::Owned(left) = &mut left {
        left.zones.sort_by_key(|saved| !saved.is_open);
        let mut open = left.zones.iter().filter(|saved| saved.is_open);
        let is_open = |zone| open.clone().any(|saved| saved.zone == zone);
        if !left.active.is_some_and(is_open) {
            left.active = left.active.and(open.next().map(|saved| saved.zone));
        }
    }
    Ok((left, report))
}

/// Takes the travellers out of `sheet`, that of `zone`, with all that hangs from them; returns
/// what it said of them, and who they are.
fn let_off(
    sheet: &mut SaveRecord,
    zone: ZoneId,
    level: AssetUUID,
    stamps: &dyn StampSource,
) -> Result<(Option<SaveRecord>, HashSet<PersistentId>), LoadFailure> {
    let mut hierarchy = Hierarchy::default();
    hierarchy.note_moves(&sheet.sheet, |_| true);
    hierarchy.note_parents(&sheet.sheet.drawn);
    hierarchy.note_made(sheet, stamps)?;

    let mut there = sheet.clone();
    let is_laid = |root: PersistentId| !hierarchy.lacking().contains_key(&root);
    there.imprints.retain(|imprint| is_laid(imprint.root));
    let (unfolded, _) = unfolded(&there, stamps)?;
    let asleep = sheet.outlines.iter();
    let asleep = asleep.filter(|one| one.traveller.is_some() && !is_laid(one.root));
    let travellers = travellers_of(&unfolded.drawn).map(|(id, _)| id);
    let travellers = travellers.chain(asleep.map(|one| one.root));
    // An imprint is let off whole: a part of it is not told from its root by a save.
    let travellers = travellers.map(|id| hierarchy.root_of(id).unwrap_or(id));
    let drawn = &sheet.sheet.drawn.entities;
    let listed = drawn.iter().copied().collect();
    let marked: HashMap<_, _> = travellers.map(|id| (id, Needs::from([level]))).collect();
    let aboard = hierarchy.beneath(drawn, &listed, &marked, &Needs::new());
    if aboard.is_empty() {
        return Ok((None, HashSet::new()));
    }

    let is_aboard = |id: &PersistentId| {
        let root = hierarchy.root_of(*id).unwrap_or(*id);
        aboard.contains_key(&root)
    };
    let mut parties = taken_out(sheet, |id| aboard.contains_key(&id).then_some(zone.as_id()));
    let mut party = parties.remove(&zone.as_id()).unwrap_or_default();
    let is_first = |id: &PersistentId| {
        let parent = hierarchy.parent(*id);
        parent.is_some_and(|parent| !is_aboard(&parent))
    };
    for id in aboard.keys().filter(|id| is_first(id)) {
        let imprint = party.imprints.iter_mut().find(|one| one.root == *id);
        let sheet = match imprint {
            Some(imprint) => &mut imprint.sheet,
            None => &mut party.sheet,
        };
        forget_the_parent(sheet, *id);
    }
    // One of the level they carried stays in it, where it has it.
    retain(&mut sheet.sheet, |id, name| {
        let parent = hierarchy.parent(id);
        name != PARENT || !parent.is_some_and(|parent| is_aboard(&parent))
    });
    let everyone = unfolded.drawn.entities.iter().chain(aboard.keys());
    let everyone = everyone.copied().filter(is_aboard).collect();
    Ok((Some(party), everyone))
}

/// Returns the sheet of `save` that `key` names, decoded.
pub(in crate::scene) fn sheet_of(
    save: &SaveFile,
    key: SheetKey,
) -> Result<SaveRecord, SceneLoadError> {
    let damaged = SceneLoadError::Read(SceneFileReadError::Damaged(Some(key)));
    let sheet = save.sheet(key).ok_or(damaged)?;
    read_save_file(sheet).map_err(SceneLoadError::Read)
}

/// Has the sheet of `save` that `key` names say `sheet`, in the encoding it had.
pub(in crate::scene) fn rewrite(
    save: &mut SaveFile,
    key: SheetKey,
    sheet: &SaveRecord,
) -> Result<(), SceneLoadError> {
    let encoding = save.sheet(key).map(encoding_of).unwrap_or_default();
    let named = encoding_named(&encoding);
    let unknown = SceneFileReadError::UnknownEncoding(encoding);
    let encoding = named.ok_or(SceneLoadError::Read(unknown))?;
    let written = write_save_file(sheet, encoding);
    let written = written.map_err(|error| LoadFailure::new(error.0))?;
    save.set_sheet(key, written);
    Ok(())
}
