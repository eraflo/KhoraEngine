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

//! A save as directives change it: what they said of it is written once, at the end.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::ZoneId;

use crate::scene::dormant::{rewrite, sheet_of};
use crate::scene::{SaveFile, SaveRecord, SceneLoadError, SheetKey};

/// A save being changed, its sheets decoded.
#[derive(Clone)]
pub(super) struct Draft {
    /// The save, its sheets as they were.
    pub(super) save: SaveFile,
    sheets: BTreeMap<SheetKey, Rc<SaveRecord>>,
    changed: BTreeSet<SheetKey>,
}

impl Draft {
    pub(super) fn of(save: &SaveFile) -> Result<Self, String> {
        let zones = save.zones.iter().map(|saved| SheetKey::Zone(saved.zone));
        let sheets = [SheetKey::Game].into_iter().chain(zones).map(|key| {
            let sheet = sheet_of(save, key).map_err(why)?;
            Ok::<_, String>((key, Rc::new(sheet)))
        });
        Ok(Self {
            sheets: sheets.collect::<Result<_, _>>()?,
            save: save.clone(),
            changed: BTreeSet::new(),
        })
    }

    /// Returns the places of the game opened from `level`: the game itself, `None`, or its zones.
    pub(super) fn places_of(&self, level: AssetUUID) -> Vec<Option<ZoneId>> {
        let own = (self.save.level == Some(level)).then_some(None);
        let zones = self.save.zones.iter();
        let zones = zones.filter(|saved| saved.level == level);
        own.into_iter()
            .chain(zones.map(|saved| Some(saved.zone)))
            .collect()
    }

    /// Returns which sheets the save has.
    pub(super) fn keys(&self) -> Vec<SheetKey> {
        self.sheets.keys().copied().collect()
    }

    /// Returns the sheet `key` names; an empty one when there is none.
    pub(super) fn sheet(&self, key: SheetKey) -> Rc<SaveRecord> {
        self.sheets.get(&key).cloned().unwrap_or_default()
    }

    /// Has the sheet `key` names be `sheet`, which differs from it: what it was written over is
    /// told no more, so its bodies load awake.
    pub(super) fn set(&mut self, key: SheetKey, mut sheet: SaveRecord) {
        sheet.over = None;
        self.sheets.insert(key, Rc::new(sheet));
        self.changed.insert(key);
    }

    /// Has the sheet `key` names be `sheet`, which lies over the same and leads to the same bodies.
    pub(super) fn set_still(&mut self, key: SheetKey, sheet: SaveRecord) {
        self.sheets.insert(key, Rc::new(sheet));
        self.changed.insert(key);
    }

    /// Returns the draft without the zones that `was`, the save before, had not, and that hold
    /// nothing: those an entity only went through.
    pub(super) fn but_empty(mut self, was: &SaveFile) -> Self {
        let known: BTreeSet<ZoneId> = was.zones.iter().map(|saved| saved.zone).collect();
        let homes: BTreeSet<ZoneId> = self.save.away.iter().filter_map(|away| away.home).collect();
        let empty = self.save.zones.iter().filter(|saved| {
            let sheet = self.sheet(SheetKey::Zone(saved.zone));
            let is_empty = sheet.sheet.is_empty()
                && sheet.imprints.is_empty()
                && sheet.outlines.is_empty()
                && saved.guests.is_empty()
                && saved.asleep.is_empty();
            is_empty && !known.contains(&saved.zone) && !homes.contains(&saved.zone)
        });
        let empty: Vec<ZoneId> = empty.map(|saved| saved.zone).collect();
        for zone in empty {
            self.save.remove_zone(zone);
            self.sheets.remove(&SheetKey::Zone(zone));
            self.changed.remove(&SheetKey::Zone(zone));
        }
        self
    }

    /// Returns the save, the sheets changed written again.
    pub(super) fn finished(mut self) -> Result<SaveFile, String> {
        for key in &self.changed {
            rewrite(&mut self.save, *key, &self.sheets[key]).map_err(why)?;
        }
        Ok(self.save)
    }
}

/// Returns the key of the sheet of `place`: a zone, or the game itself.
pub(super) fn key_of(place: Option<ZoneId>) -> SheetKey {
    place.map_or(SheetKey::Game, SheetKey::Zone)
}

fn why(error: SceneLoadError) -> String {
    match error {
        SceneLoadError::Read(error) => error.to_string(),
        SceneLoadError::Load(failure) => failure.message,
        SceneLoadError::Section(unread) => unread.to_string(),
        // A sheet lies over no level of its own.
        SceneLoadError::OtherLevel { .. } => "the save is of another level".to_owned(),
    }
}
