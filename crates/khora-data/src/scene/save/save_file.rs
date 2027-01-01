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

//! The file of a saved game: an index, then a sheet for the game itself and one for each zone.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::scene::{SceneFile, SAVE_MAGIC_BYTES};
use serde::{Deserialize, Serialize};

use crate::scene::file::{check_save_format, encoding_of, file_with};
use crate::scene::{Away, SceneFileReadError};

/// The encoding a saved game's file names in its header.
pub const SAVE_ENCODING_ID: &str = "KH_SAVE_V3";

/// The size of the digest of a part, in bytes.
const DIGEST: usize = blake3::OUT_LEN;

/// Which part of a saved game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SheetKey {
    /// The game's own: what is of no zone.
    Game,
    /// A zone's, open or left.
    Zone(ZoneId),
    /// No sheet: what one of [`SaveFile::away`] holds, by its place there.
    Away(u32),
}

impl std::fmt::Display for SheetKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Game => f.write_str("the game itself"),
            Self::Zone(zone) => write!(f, "the zone {:#x}", zone.as_id().to_bits()),
            Self::Away(place) => write!(f, "what left its level, number {place}"),
        }
    }
}

/// A zone of a saved game, but what was done in it: that is in its sheet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedZone {
    /// The zone.
    pub zone: ZoneId,
    /// The level it was opened from.
    pub level: AssetUUID,
    /// Whether it was in the world as the game was saved.
    pub is_open: bool,
    /// Whom its sheet names outside it: what it calls each, a traveller by its name, then who
    /// that is.
    pub names: Vec<(PersistentId, PersistentId)>,
    /// Those of it that something elsewhere in the game names, asleep with it.
    pub asleep: Vec<PersistentId>,
    /// Those its sheet draws that came from elsewhere, kept in [`SaveFile::away`].
    pub guests: Vec<PersistentId>,
}

/// A saved game: its zones, and the sheets that say what was done in each.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SaveFile {
    /// The level of the game itself; `None` when all of it is in zones.
    pub level: Option<AssetUUID>,
    /// Its zones: those open first, in the order opened.
    pub zones: Vec<SavedZone>,
    /// Whom the game's own sheet names outside it, as a zone's does.
    pub names: Vec<(PersistentId, PersistentId)>,
    /// The zone new entities belonged to.
    pub active: Option<ZoneId>,
    /// Every traveller the game had met, dead or alive.
    pub met: Vec<PersistentId>,
    /// Those away from the level they came from, as it had them.
    pub away: Vec<Arc<Away>>,
    /// Those of its levels that hang from one gone elsewhere, and have not come to it yet.
    pub waiting: Vec<PersistentId>,
    /// What the game keeps outside its world, each section by its name, as it was written.
    pub sections: BTreeMap<String, Vec<u8>>,
    /// The names of the studio's directives it needs no more.
    pub directives: BTreeSet<String>,
    sheets: BTreeMap<SheetKey, SceneFile>,
}

impl SaveFile {
    /// Reads the saved game `file` holds, every part checked against its digest.
    ///
    /// No sheet is decoded.
    ///
    /// # Errors
    ///
    /// The file is no game save, is of another format, or a part of it is damaged: the
    /// [`Damaged`](SceneFileReadError::Damaged) says which.
    pub fn read(file: &SceneFile) -> Result<Self, SceneFileReadError> {
        check_save_format(file)?;
        let encoding = encoding_of(file);
        if encoding != SAVE_ENCODING_ID {
            return Err(SceneFileReadError::UnknownEncoding(encoding));
        }
        let damaged = SceneFileReadError::Damaged(None);
        let (index, mut rest) = index_of(&file.payload).ok_or(damaged.clone())?;
        let mut save = Self {
            level: index.level,
            zones: index.zones,
            names: index.names,
            active: index.active,
            met: index.met,
            away: Vec::new(),
            waiting: index.waiting,
            sections: BTreeMap::new(),
            directives: index.directives,
            sheets: BTreeMap::new(),
        };
        let mut next = |len| {
            let len = usize::try_from(len).ok()?;
            let part;
            (part, rest) = rest.split_at_checked(len)?;
            Some(part)
        };
        let mut records = BTreeMap::new();
        for SheetPlace { key, len, digest } in index.sheets {
            let sheet = next(len).ok_or(damaged.clone())?;
            let sheet = (blake3::hash(sheet) == digest)
                .then(|| SceneFile::from_bytes(sheet).ok())
                .flatten()
                .ok_or(SceneFileReadError::Damaged(Some(key)))?;
            let twice = match key {
                SheetKey::Away(place) => records.insert(place, sheet),
                _ => save.sheets.insert(key, sheet),
            };
            if twice.is_some() {
                return Err(damaged);
            }
        }
        for SectionPlace { name, len, digest } in index.sections {
            let section = next(len).ok_or(damaged.clone())?;
            if blake3::hash(section) != digest {
                return Err(SceneFileReadError::DamagedSection(name));
            }
            if save.sections.insert(name, section.to_vec()).is_some() {
                return Err(damaged);
            }
        }
        for (place, away) in (0..).zip(index.away) {
            let record = records.remove(&place).ok_or(damaged.clone())?;
            save.away.push(Arc::new(Away {
                home: away.home,
                level: away.level,
                ids: away.ids,
                record,
            }));
        }
        if !rest.is_empty() || !records.is_empty() || !save.agrees() {
            return Err(damaged);
        }
        Ok(save)
    }

    /// Returns the file this saved game is written as.
    ///
    /// It holds every sheet as it was given, one no zone lists too: [`read`](Self::read)
    /// refuses what does not agree.
    pub fn to_file(&self) -> SceneFile {
        let mut sheets = Vec::with_capacity(self.sheets.len() + self.away.len());
        let mut parts = Vec::new();
        let records = (0..).zip(&self.away);
        let records = records.map(|(place, away)| (SheetKey::Away(place), &away.record));
        let given = self.sheets.iter().map(|(key, sheet)| (*key, sheet));
        for (key, sheet) in given.chain(records) {
            let sheet = sheet.to_bytes();
            sheets.push(SheetPlace {
                key,
                len: sheet.len() as u64,
                digest: blake3::hash(&sheet).into(),
            });
            parts.extend(sheet);
        }
        let sections = self.sections.iter().map(|(name, section)| {
            parts.extend(section);
            SectionPlace {
                name: name.clone(),
                len: section.len() as u64,
                digest: blake3::hash(section).into(),
            }
        });
        let sections = sections.collect();
        let index = Index {
            level: self.level,
            zones: self.zones.clone(),
            names: self.names.clone(),
            active: self.active,
            met: self.met.clone(),
            away: self.away.iter().map(|away| AwayPlace::of(away)).collect(),
            waiting: self.waiting.clone(),
            directives: self.directives.clone(),
            sheets,
            sections,
        };
        let mut payload = index.to_bytes();
        payload.extend(parts);
        let file = file_with(SAVE_MAGIC_BYTES, SAVE_ENCODING_ID, payload);
        file.unwrap_or_else(|error| unreachable!("the id fits a header: {error}"))
    }

    /// Returns the sheet `key` names, as its bytes are in the file.
    pub fn sheet(&self, key: SheetKey) -> Option<&SceneFile> {
        self.sheets.get(&key)
    }

    /// Has the sheet `key` names be `sheet`, in the place of the one it had.
    pub fn set_sheet(&mut self, key: SheetKey, sheet: SceneFile) {
        self.sheets.insert(key, sheet);
    }

    /// Has the game know `zone` no more, nor its sheet.
    pub(in crate::scene) fn remove_zone(&mut self, zone: ZoneId) {
        self.zones.retain(|saved| saved.zone != zone);
        self.sheets.remove(&SheetKey::Zone(zone));
    }

    /// Returns whether each zone is listed once, and has its sheet as the game does, with none
    /// besides, and the active one is open.
    fn agrees(&self) -> bool {
        let open = self.zones.iter().filter(|saved| saved.is_open);
        let mut open = open.map(|saved| saved.zone);
        if self
            .active
            .is_some_and(|active| !open.any(|zone| zone == active))
        {
            return false;
        }
        let zones = self.zones.iter().map(|saved| SheetKey::Zone(saved.zone));
        let keys: BTreeSet<SheetKey> = zones.chain([SheetKey::Game]).collect();
        keys.len() == self.zones.len() + 1 && self.sheets.keys().eq(&keys)
    }
}

/// What a saved game holds beside its sheets and sections, and where each of those is.
#[derive(Serialize, Deserialize)]
struct Index {
    level: Option<AssetUUID>,
    zones: Vec<SavedZone>,
    names: Vec<(PersistentId, PersistentId)>,
    active: Option<ZoneId>,
    met: Vec<PersistentId>,
    /// In the order of their numbers.
    away: Vec<AwayPlace>,
    waiting: Vec<PersistentId>,
    directives: BTreeSet<String>,
    /// In the order they follow the index.
    sheets: Vec<SheetPlace>,
    /// In the order they follow the sheets.
    sections: Vec<SectionPlace>,
}

impl Index {
    /// Returns the index as it starts a payload: its length, its digest, then what it says.
    fn to_bytes(&self) -> Vec<u8> {
        let index = rmp_serde::to_vec(self)
            .unwrap_or_else(|error| unreachable!("plain values are written: {error}"));
        let mut bytes = (index.len() as u64).to_le_bytes().to_vec();
        bytes.extend(blake3::hash(&index).as_bytes());
        bytes.extend(index);
        bytes
    }
}

/// Who left a level, but for what it held of them: a part of the file has it.
#[derive(Serialize, Deserialize)]
struct AwayPlace {
    home: Option<ZoneId>,
    level: AssetUUID,
    ids: BTreeSet<PersistentId>,
}

impl AwayPlace {
    fn of(away: &Away) -> Self {
        Self {
            home: away.home,
            level: away.level,
            ids: away.ids.clone(),
        }
    }
}

/// Which sheet comes next in a file, and what tells it is as it was written.
#[derive(Serialize, Deserialize)]
struct SheetPlace {
    key: SheetKey,
    len: u64,
    digest: [u8; DIGEST],
}

/// Which section comes next in a file, and what tells it is as it was written.
#[derive(Serialize, Deserialize)]
struct SectionPlace {
    name: String,
    len: u64,
    digest: [u8; DIGEST],
}

/// Returns the index `payload` starts with, and what follows; `None` for one damaged.
fn index_of(payload: &[u8]) -> Option<(Index, &[u8])> {
    let (len, rest) = payload.split_first_chunk::<8>()?;
    let (digest, rest) = rest.split_first_chunk::<DIGEST>()?;
    let len = usize::try_from(u64::from_le_bytes(*len)).ok()?;
    let (index, rest) = rest.split_at_checked(len)?;
    if blake3::hash(index) != *digest {
        return None;
    }
    Some((rmp_serde::from_slice(index).ok()?, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns the file `index` starts, `sheets` behind it: sealed as an engine seals its own.
    fn sealed(index: &[u8], sheets: &[u8]) -> SceneFile {
        let mut payload = (index.len() as u64).to_le_bytes().to_vec();
        payload.extend(blake3::hash(index).as_bytes());
        payload.extend(index);
        payload.extend(sheets);
        file_with(SAVE_MAGIC_BYTES, SAVE_ENCODING_ID, payload).expect("it is wrapped")
    }

    /// Returns an index whose one sheet, the game's, is said to be `sheet` and `len` long.
    fn claiming(sheet: &[u8], len: u64) -> Vec<u8> {
        let index = Index {
            level: None,
            zones: Vec::new(),
            names: Vec::new(),
            active: None,
            met: Vec::new(),
            away: Vec::new(),
            waiting: Vec::new(),
            directives: BTreeSet::new(),
            sheets: vec![SheetPlace {
                key: SheetKey::Game,
                len,
                digest: blake3::hash(sheet).into(),
            }],
            sections: Vec::new(),
        };
        rmp_serde::to_vec(&index).expect("written")
    }

    /// **A good digest makes no claim true**: whoever forges an index can seal it, and a count
    /// of billions or a length past the end is refused all the same.
    #[test]
    fn an_index_sealed_by_whoever_forged_it_is_refused() {
        let sheet = file_with(SAVE_MAGIC_BYTES, "KH_COMPACT", vec![1; 9]);
        let sheet = sheet.expect("it is wrapped").to_bytes();
        let honest = claiming(&sheet, sheet.len() as u64);
        assert!(SaveFile::read(&sealed(&honest, &sheet)).is_ok());

        for len in [0, 1, sheet.len() as u64 + 1, u64::MAX] {
            let forged = sealed(&claiming(&sheet, len), &sheet);
            assert!(SaveFile::read(&forged).is_err(), "{len} bytes");
        }
        // An array of four billion, in the place of each byte of the index.
        for at in 0..honest.len() {
            let mut index = honest.clone();
            index.splice(at..=at, [0xDD, 0xFF, 0xFF, 0xFF, 0xFF]);
            let forged = sealed(&index, &sheet);
            assert!(SaveFile::read(&forged).is_err(), "byte {at}");
        }
    }

    /// Returns a saved game that keeps two of the house away from it.
    fn keeping_two() -> SaveFile {
        let record = |byte| file_with(*b"KHORASCN", "KH_COMPACT", vec![byte; 9]);
        let away = |n: u64| Away {
            home: None,
            level: AssetUUID::new_v5("levels/house.kscene"),
            ids: [PersistentId::authored(n)].into(),
            record: record(n as u8).expect("it is wrapped"),
        };
        let mut save = SaveFile {
            away: vec![Arc::new(away(1)), Arc::new(away(2))],
            waiting: vec![PersistentId::authored(3)],
            ..SaveFile::default()
        };
        let game = file_with(SAVE_MAGIC_BYTES, "KH_COMPACT", vec![1; 9]);
        save.set_sheet(SheetKey::Game, game.expect("it is wrapped"));
        save
    }

    /// Returns how an index writes the part `number` of those that left.
    fn as_listed(number: u32) -> Vec<u8> {
        rmp_serde::to_vec(&SheetKey::Away(number)).expect("written")
    }

    /// **The parts of who left are numbered in turn, each once**: an index sealed by whoever
    /// forged it, that lists one twice, skips one, or names one past the last, is refused.
    #[test]
    fn the_parts_of_who_left_are_each_listed_once() {
        let save = keeping_two();
        let file = save.to_file();
        let (_, parts) = index_of(&file.payload).expect("it is sound");
        let index = file.payload.len() - parts.len();
        let index = &file.payload[8 + DIGEST..index];
        let second = as_listed(1);
        let mut windows = index.windows(second.len());
        let at = windows.position(|window| window == second);
        let at = at.expect("the index lists the second");
        assert!(SaveFile::read(&sealed(index, parts)) == Ok(save));

        for number in [0, 2, 7, u32::MAX] {
            let mut forged = index.to_vec();
            forged.splice(at..at + second.len(), as_listed(number));
            let read = SaveFile::read(&sealed(&forged, parts));
            assert!(read.is_err(), "the second told as number {number}");
        }
    }

    /// **A part of who left that is not there is missed**, the last one or the first.
    #[test]
    fn a_part_of_who_left_that_is_missing_is_refused() {
        let save = keeping_two();
        let file = save.to_file();
        assert!(SaveFile::read(&file) == Ok(save.clone()), "it is sound");
        for away in &save.away {
            let kept = away.record.to_bytes();
            let mut windows = file.payload.windows(kept.len());
            let at = windows.position(|window| window == kept);
            let at = at.expect("it is in the file");
            let mut payload = file.payload.clone();
            payload.drain(at..at + kept.len());
            let short = file_with(SAVE_MAGIC_BYTES, SAVE_ENCODING_ID, payload);
            assert!(SaveFile::read(&short.expect("it is wrapped")).is_err());
        }
    }
}
