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

//! The file of a saved game: what it was given is what is read.

use khora_core::scene::SAVE_MAGIC_BYTES;

use super::*;
use crate::scene::{SceneFileReadError, SAVE_ENCODING_ID};

/// Returns `file` as it is read back from the disk.
fn from_disk(file: &SceneFile) -> SceneFile {
    SceneFile::from_bytes(&file.to_bytes()).expect("the container parses")
}

/// **A saved game reads as it was written**: its level, its zones in the order opened, who bore
/// each name, who sleeps, who was met, and each sheet, byte for byte.
#[test]
fn a_saved_game_reads_as_it_was_written() {
    let mut save = a_save();
    let names = |n: u64| vec![(PersistentId::named("traveller:hero"), id(n))];
    save.names = names(40);
    save.zones[2].names = names(41);
    save.zones[2].asleep = vec![id(1), id(7)];
    save.met = vec![id(40), id(41)];

    let file = from_disk(&save.to_file());

    assert_eq!(file.header.magic_bytes, SAVE_MAGIC_BYTES);
    let encoding = String::from_utf8_lossy(&file.header.encoding_id);
    assert_eq!(encoding.trim_end_matches('\0'), SAVE_ENCODING_ID);
    let read = SaveFile::read(&file).expect("it reads");
    assert_eq!(read, save);
    for key in [SheetKey::Game, SheetKey::Zone(zone(2))] {
        let [read, written] = [&read, &save].map(|save| save.sheet(key).expect("it is there"));
        assert!(read.to_bytes() == written.to_bytes(), "{key}");
    }
    assert!(read.sheet(SheetKey::Zone(zone(9))).is_none());
    assert!(
        read.to_file().to_bytes() == file.to_bytes(),
        "the same file"
    );
}

/// **A game that opened no zone has its own sheet alone**, over its level or none.
#[test]
fn a_game_of_no_zone_has_its_own_sheet_alone() {
    for level in [Some(asset(HOUSE)), None] {
        let mut save = SaveFile::default();
        save.level = level;
        save.set_sheet(SheetKey::Game, sheet(None, 10.0, 100));

        let read = SaveFile::read(&from_disk(&save.to_file())).expect("it reads");

        assert_eq!((read.level, read.zones.len()), (level, 0));
        assert!(read.sheet(SheetKey::Game).is_some());
    }
}

/// **A sheet given again takes the place of the one it had**, the others as they were.
#[test]
fn a_sheet_given_again_replaces_the_one_before() {
    let mut save = a_save();
    let [first, second] = [1, 2].map(|n| SheetKey::Zone(zone(n)));
    let other = save.sheet(second).expect("given").to_bytes();
    let newer = sheet(Some(1), 77.0, 177);

    save.set_sheet(first, newer.clone());

    let read = SaveFile::read(&save.to_file()).expect("it reads");
    let bytes = |key| read.sheet(key).expect("it is there").to_bytes();
    assert!(bytes(first) == newer.to_bytes());
    assert!(bytes(second) == other);
}

/// **Neither a scene nor a sheet alone is a saved game.**
#[test]
fn a_scene_is_no_saved_game() {
    let scene = SaveFile::read(&file(&trees()));
    assert_eq!(scene, Err(SceneFileReadError::NotASave));
    assert!(SaveFile::read(&sheet(None, 1.0, 100)).is_err());
}
