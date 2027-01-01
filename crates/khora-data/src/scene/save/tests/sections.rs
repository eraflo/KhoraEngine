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

//! What a game keeps outside its world, in the file of its save.

use khora_core::scene::SAVE_MAGIC_BYTES;

use super::super::{write_game, GameToSave};
use super::*;
use crate::scene::file::file_with;
use crate::scene::{HeldSections, SceneFileReadError, SAVE_ENCODING_ID};

/// The size of each section of [`with_sections`]: one its index alone would write so.
const SIZE: usize = 0x1234;

/// How an index writes [`SIZE`].
const SIZE_WRITTEN: [u8; 3] = [0xCD, 0x12, 0x34];

/// The names of the sections of [`with_sections`], as long as one another.
const NAMES: [&str; 2] = ["clock", "quest"];

/// Returns [`a_save`] with two sections.
fn with_sections() -> SaveFile {
    let mut save = a_save();
    for (name, byte) in NAMES.into_iter().zip([0xA7, 0xB9]) {
        save.sections.insert(name.to_owned(), vec![byte; SIZE]);
    }
    save
}

/// Returns where `part` starts in `payload`.
#[track_caller]
fn place_of(payload: &[u8], part: &[u8]) -> usize {
    let mut windows = payload.windows(part.len());
    let place = windows.position(|window| window == part);
    place.expect("it is in the file as it was given")
}

/// Returns `file` with one bit of its payload's byte `at` changed.
fn changed_at(file: &SceneFile, at: usize) -> SceneFile {
    let mut changed = file.clone();
    changed.payload[at] ^= 0x10;
    changed
}

/// Returns `file` with its index, then its parts, as `forge` leaves them, sealed as an engine
/// seals its own.
fn forged(file: &SceneFile, forge: impl FnOnce(&mut Vec<u8>, &mut Vec<u8>)) -> SceneFile {
    let (len, rest) = file.payload.split_at(8);
    let len = u64::from_le_bytes(len.try_into().expect("eight bytes")) as usize;
    let (index, parts) = rest[blake3::OUT_LEN..].split_at(len);
    let (mut index, mut parts) = (index.to_vec(), parts.to_vec());
    forge(&mut index, &mut parts);
    let mut payload = (index.len() as u64).to_le_bytes().to_vec();
    payload.extend(blake3::hash(&index).as_bytes());
    payload.extend(index);
    payload.extend(parts);
    file_with(SAVE_MAGIC_BYTES, SAVE_ENCODING_ID, payload).expect("it is wrapped")
}

/// **A save holds its sections as they were given**, beside its sheets, an empty one too.
#[test]
fn a_saved_game_holds_its_sections() {
    let mut save = with_sections();
    save.sections.insert("empty".to_owned(), Vec::new());

    let file = SceneFile::from_bytes(&save.to_file().to_bytes()).expect("the container parses");

    let read = SaveFile::read(&file).expect("it reads");
    assert_eq!(read.sections, save.sections);
    assert!(read == save, "its sheets are as they were");
    assert!(read.to_file().to_bytes() == file.to_bytes(), "the same");
}

/// **A byte changed in a section names that section**, one in a sheet the sheet, one in the
/// index the index, and nothing is loaded.
#[test]
fn a_damaged_section_is_named() {
    let save = with_sections();
    let file = save.to_file();
    for (name, bytes) in &save.sections {
        let start = place_of(&file.payload, bytes);
        for at in [start, start + SIZE / 2, start + SIZE - 1] {
            let damaged = changed_at(&file, at);
            let named = SceneFileReadError::DamagedSection(name.clone());
            assert!(named.to_string().contains(name.as_str()));
            assert_eq!(SaveFile::read(&damaged), Err(named), "byte {at}");
            let mut world = World::new();
            assert!(prepare(&mut world, &damaged).is_err());
            assert_eq!(world.entity_count(), 0);
        }
    }

    let sheet = save.sheet(SheetKey::Game).expect("given").to_bytes();
    let in_a_sheet = changed_at(&file, place_of(&file.payload, &sheet));
    let named = SceneFileReadError::Damaged(Some(SheetKey::Game));
    assert_eq!(SaveFile::read(&in_a_sheet), Err(named));
    let in_the_index = changed_at(&file, place_of(&file.payload, NAMES[1].as_bytes()));
    let named = SceneFileReadError::Damaged(None);
    assert_eq!(SaveFile::read(&in_the_index), Err(named));
}

/// **An index that claims sections it does not hold is refused**, sealed though it is: one
/// listed twice, a length that is not its own, a section missing or one too many.
#[test]
fn hostile_sections_are_refused() {
    let save = with_sections();
    let file = save.to_file();
    let honest = forged(&file, |_, _| {});
    assert!(
        SaveFile::read(&honest) == Ok(save),
        "the one forged is sound"
    );

    let twice = forged(&file, |index, _| {
        let at = place_of(index, NAMES[1].as_bytes());
        index.splice(at..at + NAMES[1].len(), NAMES[0].bytes());
    });
    assert!(SaveFile::read(&twice).is_err(), "one listed twice");

    let one_more = (SIZE as u16 + 1).to_be_bytes();
    let one_less = (SIZE as u16 - 1).to_be_bytes();
    let claims: [&[u8]; 5] = [
        &[0],
        &[0xCD, one_less[0], one_less[1]],
        &[0xCD, one_more[0], one_more[1]],
        &[0xCE, 0xFF, 0xFF, 0xFF, 0xFF],
        &[0xCF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF],
    ];
    for name in NAMES {
        for claim in claims {
            let claiming = forged(&file, |index, _| {
                let named = place_of(index, name.as_bytes());
                let at = named + place_of(&index[named..], &SIZE_WRITTEN);
                index.splice(at..at + SIZE_WRITTEN.len(), claim.iter().copied());
            });
            assert!(SaveFile::read(&claiming).is_err(), "`{name}`: {claim:?}");
        }
        let missing = forged(&file, |_, parts| {
            let at = place_of(parts, &with_sections().sections[name]);
            parts.drain(at..at + SIZE);
        });
        assert!(SaveFile::read(&missing).is_err(), "`{name}` is missing");
    }
    let longer = forged(&file, |_, parts| parts.push(0));
    assert!(SaveFile::read(&longer).is_err(), "a byte of no part");
}

/// **What the zones of a game hold of its sections goes through its save**, written and read
/// back.
#[test]
fn a_game_written_holds_the_sections_of_its_zones() {
    let given = with_sections();
    let zones = GameZones {
        sections: HeldSections::of_file(&given),
        ..GameZones::default()
    };
    let game = GameToSave {
        world: &World::new(),
        level: None,
        zones: &zones,
        levels: &crate::scene::NoLevels,
    };

    let (file, _) = write_game(game, &CompactEncoding, &NoStamps).expect("written");

    let read = SaveFile::read(&file).expect("it reads");
    assert_eq!(read.sections, given.sections);
    let mut world = World::new();
    let read = prepare_over(&mut world, &file, None, &Levels::new());
    let (_, _, zones) = read.unwrap_or_else(|why| panic!("it is prepared: {why:?}"));
    let sections = zones.sections.to_bytes().expect("kept as bytes");
    assert_eq!(sections, given.sections);
}
