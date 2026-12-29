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

//! What a zone cannot be opened from, or as, and what is left then: everything as it was.

use khora_core::asset::AssetUUID;
use khora_core::ecs::ZoneId;
use khora_data::ecs::AudioListener;
use khora_io::zones::{ZoneRefused, ZoneStage, ZoneState};

use super::rig::{put, stand, zone_of_level, Journey};
use crate::stamped_project::asset;

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";
const CAVE: &str = "levels/cave.kscene";

/// Opens the level at `path`, which does not read, and returns why.
#[track_caller]
fn refusal(journey: &mut Journey, path: &str) -> String {
    let before = (
        journey.states(),
        journey.engine.world.entity_count(),
        journey.engine.world.active_zone(),
    );
    let ticket = journey.open(path);
    journey.settle();
    let outcome = journey.engine.hub().take_outcome(ticket);
    let refused = outcome.expect("it is told").expect_err("it does not read");
    let after = (
        journey.states(),
        journey.engine.world.entity_count(),
        journey.engine.world.active_zone(),
    );
    assert_eq!(after, before, "nothing of it is there");
    refused.to_string()
}

/// Returns `file` with every `name` in it written `other`, of the same length.
#[track_caller]
fn renamed(file: &[u8], name: &[u8], other: &[u8]) -> Vec<u8> {
    let mut file = file.to_vec();
    let is_name = |at: &usize| file[*at..].starts_with(name);
    let found: Vec<usize> = (0..file.len()).filter(is_name).collect();
    assert!(!found.is_empty(), "the file holds the name");
    for at in found {
        file[at..at + name.len()].copy_from_slice(other);
    }
    file
}

/// **A level that does not read opens nothing, and says why**: a file that is not there, one
/// that is no scene, one holding a component nobody knows. Mended, it opens.
#[test]
fn a_level_that_cannot_be_read_opens_nothing() {
    let mut journey = Journey::with_woods(&[TOWN, WOOD]);
    journey.levels.edit(WOOD, |world| {
        let ear = put(world, 4, "Ear", 4.0);
        world.add_component(ear, AudioListener).expect("new");
    });
    let good = journey.levels.read(WOOD);
    let unknown = renamed(&good, b"AudioListener", b"AudioLoudness");
    for opened_beside in [false, true] {
        if opened_beside {
            journey.arrive(TOWN);
        }
        journey.levels.remove(WOOD);
        let why = refusal(&mut journey, WOOD);
        assert!(why.contains("nobody wrote the level"), "{why}");
        journey.levels.write(WOOD, b"a shopping list".to_vec());
        assert!(!refusal(&mut journey, WOOD).is_empty());
        journey.levels.write(WOOD, unknown.clone());
        let why = refusal(&mut journey, WOOD);
        assert!(why.contains("AudioLoudness"), "{why}");
    }
    journey.levels.write(WOOD, good);

    journey.arrive(WOOD);

    journey.the("Ear");
}

/// **A zone left whose level is broken since keeps what was done in it**, found once mended.
#[test]
fn a_zone_left_is_kept_while_its_level_does_not_read() {
    let mut journey = Journey::with_woods(&[WOOD]);
    journey.arrive(WOOD);
    let tree = journey.the("Tree 1");
    journey.walk(tree, 10.0);
    journey.leave(WOOD);
    let good = journey.levels.read(WOOD);
    journey.levels.remove(WOOD);

    let why = refusal(&mut journey, WOOD);

    assert!(why.contains("nobody wrote the level"), "{why}");
    journey.levels.write(WOOD, good);
    journey.arrive(WOOD);
    assert_eq!(journey.x(journey.the("Tree 1")), 10.0);
}

/// **Closing a zone being opened withdraws it**: nothing lands, no outcome is told, and it
/// opens again as if never asked.
#[test]
fn closing_a_zone_being_opened_withdraws_it() {
    let mut journey = Journey::with_woods(&[WOOD]);
    let wood = zone_of_level(WOOD);
    let ticket = journey.open(WOOD);
    assert_eq!(journey.stage(wood), Some(ZoneStage::Opening));

    assert!(journey.close(wood));

    journey.settle();
    assert_eq!(journey.engine.world.entity_count(), 0);
    assert_eq!(journey.engine.world.active_zone(), None);
    assert_eq!(journey.states(), []);
    let hub = journey.engine.hub();
    assert!(!hub.is_pending(ticket) && hub.take_outcome(ticket).is_none());
    assert!(!journey.close(wood), "there is nothing to close");
    journey.arrive(WOOD);
    assert_eq!(journey.engine.world.entity_count(), 3);
}

/// **A reopening withdrawn leaves the zone as it was left.**
#[test]
fn a_reopening_withdrawn_leaves_the_zone_as_it_was_left() {
    for sheets_wait in [false, true] {
        let mut journey = Journey::with_woods(&[WOOD]);
        journey.sheets_wait = sheets_wait;
        journey.arrive(WOOD);
        let tree = journey.the("Tree 1");
        journey.walk(tree, 10.0);
        journey.leave(WOOD);

        journey.open(WOOD);
        assert!(journey.close(zone_of_level(WOOD)));
        journey.settle();

        let stage = journey.stage(zone_of_level(WOOD));
        assert_eq!(stage, Some(ZoneStage::Closed { problem: None }));
        assert_eq!(journey.engine.world.entity_count(), 0);
        journey.arrive(WOOD);
        assert_eq!(journey.x(journey.the("Tree 1")), 10.0);
    }
}

/// **A zone open, or being opened, is not opened again**, from its level or another.
#[test]
fn a_zone_open_is_refused() {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    let zone = zone_of_level(WOOD);
    let refused = Err(ZoneRefused::AlreadyOpen { zone });
    let ticket = journey.open(WOOD);
    assert_eq!(journey.try_open(zone, WOOD), refused);
    journey.settle();
    journey.engine.assert_landed(ticket);

    for path in [WOOD, TOWN] {
        assert_eq!(journey.try_open(zone, path), refused);
    }

    journey.settle();
    assert_eq!(journey.engine.world.entity_count(), 3);
}

/// **A name kept for one level is not given to another**: what was done there would be lost.
#[test]
fn a_zone_name_kept_for_another_level_is_refused() {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    let zone = ZoneId::named("here");
    journey.arrive_as(zone, WOOD);
    journey.leave_zone(zone);

    let refused = journey.try_open(zone, TOWN);

    let kept = asset(WOOD);
    assert_eq!(refused, Err(ZoneRefused::OtherLevel { zone, kept }));
    journey.settle();
    assert_eq!(journey.engine.world.entity_count(), 0);
    journey.arrive_as(zone, WOOD);
}

/// **Only a zone that is there closes.**
#[test]
fn a_zone_not_open_does_not_close() {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    assert!(!journey.close(zone_of_level(WOOD)));
    journey.arrive(WOOD);
    assert!(!journey.close(zone_of_level(TOWN)));
    journey.leave(WOOD);
    assert!(!journey.close(zone_of_level(WOOD)), "it is closed already");
    stand(journey.world(), "Mine", 0.0);
    journey.settle();
    journey.the("Mine");
}

/// **The zones are listed in the order of their names**, each with its level and its stage.
#[test]
fn the_zones_are_listed_in_order() {
    let mut journey = Journey::with_woods(&[WOOD, TOWN, CAVE]);
    assert_eq!(journey.states(), []);
    journey.arrive(CAVE);
    journey.arrive(TOWN);
    journey.leave(CAVE);
    journey.open(WOOD);

    let closed = ZoneStage::Closed { problem: None };
    let state = |path: &str, stage| ZoneState {
        zone: zone_of_level(path),
        level: AssetUUID::new_v5(path),
        stage,
    };
    let mut expected = vec![
        state(WOOD, ZoneStage::Opening),
        state(TOWN, ZoneStage::Open),
        state(CAVE, closed),
    ];
    expected.sort_by_key(|state| state.zone);
    assert_eq!(journey.states(), expected);
}
