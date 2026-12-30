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

//! A saved game that is not as it was written: the part that changed is named.

use std::collections::BTreeSet;

use super::*;
use crate::scene::SceneFileReadError;

/// Returns where the sheet `key` names lies in the payload of `file`.
#[track_caller]
fn place_of(save: &SaveFile, file: &SceneFile, key: SheetKey) -> std::ops::Range<usize> {
    let sheet = save.sheet(key).expect("it is given").to_bytes();
    let mut windows = file.payload.windows(sheet.len());
    let start = windows.position(|window| window == sheet);
    let start = start.unwrap_or_else(|| panic!("{key} is in the file as it was given"));
    start..start + sheet.len()
}

/// Returns `file` with one bit of its payload's byte `at` changed.
fn changed_at(file: &SceneFile, at: usize) -> SceneFile {
    let mut changed = file.clone();
    changed.payload[at] ^= 0x10;
    changed
}

/// **A byte changed in a sheet names that sheet, one in the index names the index**, wherever it
/// is, and nothing is loaded.
#[test]
fn a_damaged_sheet_is_named() {
    let save = a_save();
    let file = save.to_file();
    let zones = [1, 2, 3].map(|n| SheetKey::Zone(zone(n)));
    let mut first_sheet = file.payload.len();
    for key in zones.into_iter().chain([SheetKey::Game]) {
        let place = place_of(&save, &file, key);
        first_sheet = first_sheet.min(place.start);
        let last = place.end - 1;
        for at in [place.start, (place.start + place.end) / 2, last] {
            let damaged = changed_at(&file, at);
            let named = Err(SceneFileReadError::Damaged(Some(key)));
            assert_eq!(SaveFile::read(&damaged), named, "{key}, byte {at}");
            let mut world = World::new();
            assert!(prepare(&mut world, &damaged).is_err());
            assert_eq!(world.entity_count(), 0);
        }
    }

    assert!(first_sheet > 0, "the index comes before the sheets");
    for at in 0..first_sheet {
        let read = SaveFile::read(&changed_at(&file, at));
        assert!(read.is_err(), "byte {at} of the index");
    }
    let index = SaveFile::read(&changed_at(&file, first_sheet / 2));
    assert_eq!(index, Err(SceneFileReadError::Damaged(None)));
}

/// **Each part that is damaged is told by words of its own**, a zone by which it is.
#[test]
fn each_damaged_part_is_told_apart() {
    let parts = [
        None,
        Some(SheetKey::Game),
        Some(SheetKey::Zone(zone(1))),
        Some(SheetKey::Zone(zone(2))),
    ];

    let told: BTreeSet<String> = (parts.iter())
        .map(|part| SceneFileReadError::Damaged(*part).to_string())
        .collect();

    assert_eq!(told.len(), parts.len(), "{told:?}");
}
