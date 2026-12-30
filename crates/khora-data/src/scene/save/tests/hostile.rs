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

//! Saved games no engine wrote: refused, whatever they claim.

use super::*;

/// Fails unless `save` is refused by whoever loads it, the world left empty.
#[track_caller]
fn assert_refused(save: &SceneFile, context: &str) {
    let mut world = World::new();
    let read = prepare(&mut world, save);
    assert!(read.is_err(), "{context}: it is not refused");
    assert_eq!(world.entity_count(), 0, "{context}");
}

/// Returns `file` holding `payload` instead of its own, its length told as it is.
fn holding(file: &SceneFile, payload: Vec<u8>) -> SceneFile {
    let mut file = file.clone();
    file.header.payload_length = payload.len() as u64;
    file.payload = payload;
    file
}

/// How a saved game that does not agree with itself is made of one that does.
type Forge = fn(&mut SaveFile);

const FORGED: [(&str, Forge); 9] = [
    ("a zone listed twice", |save| {
        save.zones.push(saved_zone(1, true));
    }),
    ("a zone listed open and left", |save| {
        save.zones.push(saved_zone(1, false));
    }),
    ("a zone without its sheet", |save| {
        save.zones.push(saved_zone(4, true));
    }),
    ("a zone left without its sheet", |save| {
        save.zones.push(saved_zone(4, false));
    }),
    ("a sheet of no zone", |save| {
        save.set_sheet(SheetKey::Zone(zone(9)), sheet(Some(9), 1.0, 109));
    }),
    ("an entity made in two open zones", |save| {
        save.set_sheet(SheetKey::Zone(zone(1)), sheet(Some(1), 1.0, 102));
    }),
    ("an entity made in a zone and in the game", |save| {
        save.set_sheet(SheetKey::Game, sheet(None, 1.0, 102));
    }),
    ("an entity alive in a zone and asleep in another", |save| {
        save.zones[2].asleep = vec![id(102)];
    }),
    ("an entity asleep in two zones", |save| {
        let mut other = saved_zone(4, false);
        other.asleep = vec![id(103)];
        save.zones[2].asleep = vec![id(103)];
        save.zones.push(other);
        save.set_sheet(SheetKey::Zone(zone(4)), sheet(Some(4), 1.0, 104));
    }),
];

/// **A file that claims what it does not hold is refused**, never followed: a length past its
/// end, a count of billions, a zone or a sheet too many or too few, one entity in two places.
#[test]
fn hostile_save_files() {
    let good = a_save().to_file();
    let mut world = World::new();
    let (read, _, _) = prepare(&mut world, &good).expect("the one they are made of reads");
    read.abandon(&mut world);
    for (what, forge) in FORGED {
        let mut save = a_save();
        forge(&mut save);
        assert_refused(&save.to_file(), what);
    }
    let sheets = SheetKey::Zone(zone(1));
    let sheet = a_save().sheet(sheets).expect("given").to_bytes();
    let mut windows = good.payload.windows(sheet.len());
    let index = windows.position(|window| window == sheet).expect("there");
    for claim in [
        &[0xFF][..],
        &[0xFF; 4],
        &[0xFF; 8],
        &[0xFF, 0xFF, 0xFF, 0x7F],
    ] {
        for at in 0..index {
            let mut payload = good.payload.clone();
            payload.splice(at..(at + claim.len()).min(payload.len()), claim.to_vec());
            if payload != good.payload {
                let context = format!("{claim:?} at byte {at}");
                assert_refused(&holding(&good, payload), &context);
            }
        }
    }
    for payload in [vec![], vec![0; 64], vec![0xFF; 64]] {
        let context = format!("{} bytes of {:?}", payload.len(), payload.first());
        assert_refused(&holding(&good, payload), &context);
    }
}

/// **A file cut short anywhere is refused**, and so is one with more behind it.
#[test]
fn a_save_cut_short_is_refused() {
    let good = a_save().to_file();
    let mut lengths: Vec<usize> = (0..good.payload.len()).step_by(23).collect();
    lengths.push(good.payload.len() - 1);
    for length in lengths {
        let short = holding(&good, good.payload[..length].to_vec());
        assert_refused(&short, &format!("{length} bytes"));
    }
    let mut longer = good.payload.clone();
    longer.extend([0; 16]);
    assert_refused(&holding(&good, longer), "sixteen bytes more");
}

/// **A sheet of a sound file may be hostile itself**: one that claims more than it holds, one
/// that is a scene.
#[test]
fn a_hostile_sheet_is_refused() {
    let key = SheetKey::Zone(zone(1));
    let sound = a_save().sheet(key).expect("given").clone();
    let mut claims = sound.clone();
    claims.header.payload_length = u64::MAX;
    let garbled = holding(&sound, vec![0xFF; 64]);
    let sheets = [
        ("a length past the end", claims),
        ("counts of billions", garbled),
        ("a scene", file(&trees())),
    ];
    for (what, hostile) in sheets {
        let mut save = a_save();
        save.set_sheet(key, hostile);
        assert_refused(&save.to_file(), what);
    }
}

/// **Names borne by no one, and travellers nobody made, bring nobody in.**
#[test]
fn names_borne_by_no_one_bring_nobody_in() {
    let mut save = a_save();
    let no_one = PersistentId::named("nobody ever made this one");
    save.met = vec![no_one; 3];
    save.zones[0].names = vec![(no_one, id(7_000))];
    let mut world = World::new();

    // Read or refused, nobody appears that no sheet made.
    if let Ok((prepared, _, _)) = prepare(&mut world, &save.to_file()) {
        land(prepared, &mut world);
        assert_eq!(world.entity_count(), 12);
        assert_eq!(world.known_as(no_one), None);
    }
}

/// **The zone that new entities are of is one open**, whatever a file says: a game that names
/// another is refused, or lands with none.
#[test]
fn an_active_zone_that_is_not_open_is_not_active_once_loaded() {
    for (what, active) in [("left", zone(3)), ("listed nowhere", zone(9))] {
        let mut save = a_save();
        save.active = Some(active);
        let mut world = World::new();

        if let Ok((prepared, _, _)) = prepare(&mut world, &save.to_file()) {
            land(prepared, &mut world);
        }

        assert_eq!(world.active_zone(), None, "a zone {what}");
    }
}
