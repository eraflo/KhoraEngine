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

//! Which levels and stamps are read for those that left them, and what comes of one that cannot
//! be read.

use khora_core::ecs::PersistentId;
use khora_core::scene::{SceneFile, SerializationGoal};
use khora_data::scene::{lay_stamp, read_scene_file};

use super::authors::{
    arrive_told, carry, edit_with, known_in, live, name_of, not_loaded, put_player, reloaded,
    retitle, traveller, Reading,
};
use super::rig::{make_traveller, zone_of_level, Journey};
use super::saved::{another, assert_same_game, file_load_reading, save};
use crate::stamped_project::{asset, edited, rename, stamp_bytes, StampedProject, TURRET};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";
const CAVE: &str = "levels/cave.kscene";

/// Returns a game in a wood, which has a player, and a town.
fn in_two_places() -> Journey {
    let mut journey = Journey::with_woods(&[WOOD, TOWN, CAVE]);
    journey.levels.edit(WOOD, |world| {
        put_player(world);
    });
    for path in [WOOD, TOWN] {
        journey.arrive(path);
    }
    journey
}

/// Takes the wood's first tree to the town, at 10.
fn take_a_crate(journey: &mut Journey) {
    let tree = live(journey, known_in(WOOD, 1));
    carry(journey, tree, Some(zone_of_level(TOWN)));
    journey.walk(tree, 10.0);
}

/// Makes the file of the wood one that does not read, or none at all.
fn spoil_the_wood(journey: &Journey, is_there: bool) {
    match is_there {
        true => journey.levels.write(WOOD, b"a shopping list".to_vec()),
        false => journey.levels.remove(WOOD),
    }
}

/// Has the author of the wood rename its first tree and its player, `whole` being its file.
fn mend_the_wood(journey: &Journey, whole: &[u8]) {
    journey.levels.write(WOOD, whole.to_vec());
    journey.levels.edit(WOOD, |world| {
        retitle(world, 1, "Oak");
        retitle(world, 9, "Hero");
    });
}

/// **A level that cannot be read leaves those that came from it as they are**: the game loads,
/// each is told, and once it reads again what its author changed comes.
#[test]
fn a_level_unreadable_leaves_its_guests_as_they_are() {
    let guests = [known_in(WOOD, 1), traveller("player")];
    for is_there in [false, true] {
        let context = format!("a file there: {is_there}");
        let mut journey = in_two_places();
        take_a_crate(&mut journey);
        journey.leave(WOOD);
        let mut file = save(&mut journey, None);
        let whole = journey.levels.read(WOOD);
        spoil_the_wood(&journey, is_there);

        for _ in 0..2 {
            let (mut again, report) = reloaded(&journey, &file, None);

            let told = not_loaded(&report);
            let is_told = guests.map(|guest| told.contains(&guest));
            assert_eq!(is_told, [true; 2], "{context}: {report:?}");
            assert_same_game(&mut again, &mut journey, &context);
            file = save(&mut again, None);
        }
        mend_the_wood(&journey, &whole);

        let (again, report) = reloaded(&journey, &file, None);

        assert_eq!(report.entries, [], "{context}");
        let names = guests.map(|guest| name_of(&again, guest));
        assert_eq!(names, ["Oak", "Hero"], "{context}");
    }
}

/// **A place opens though the level of one it holds cannot be read**, which is told; the next
/// time it opens, what the author changed comes.
#[test]
fn a_place_opens_though_the_level_of_its_guest_cannot_be_read() {
    let guest = known_in(WOOD, 1);
    for is_there in [false, true] {
        let context = format!("a file there: {is_there}");
        let mut journey = in_two_places();
        take_a_crate(&mut journey);
        for path in [WOOD, TOWN] {
            journey.leave(path);
        }
        let whole = journey.levels.read(WOOD);
        spoil_the_wood(&journey, is_there);

        let report = arrive_told(&mut journey, TOWN);

        assert_eq!(not_loaded(&report), [guest], "{context}: {report:?}");
        assert_eq!(name_of(&journey, guest), "Tree 1", "{context}");
        assert_eq!(journey.x(live(&journey, guest)), 10.0, "{context}");
        journey.leave(TOWN);
        mend_the_wood(&journey, &whole);
        let report = arrive_told(&mut journey, TOWN);
        assert_eq!(report.entries, [], "{context}");
        assert_eq!(name_of(&journey, guest), "Oak", "{context}");
        assert_eq!(journey.x(live(&journey, guest)), 10.0, "{context}");
    }
}

/// **A load reads the level of a place left for those that came from it alone**: not when no one
/// did, and once for them all, that of a place open too.
#[test]
fn a_level_is_read_only_for_its_guests() {
    for (has_guests, is_wood_left, expected) in [
        (false, true, [0, 1, 0]),
        (true, true, [1, 1, 0]),
        (true, false, [1, 1, 0]),
    ] {
        let mut journey = in_two_places();
        if has_guests {
            take_a_crate(&mut journey);
        } else {
            let player = journey.the("Player");
            assert!(journey.world().despawn(player));
        }
        if is_wood_left {
            journey.leave(WOOD);
        }
        let file = save(&mut journey, None);
        let mut again = another(&journey);
        let levels = Reading::of(&journey);

        let ticket = file_load_reading(&mut again, &file, None, levels.clone());
        again.settle();

        again.engine.assert_landed(ticket);
        let read = levels.take([WOOD, TOWN, CAVE].map(asset));
        assert_eq!(read, expected, "guests: {has_guests}, {is_wood_left}");
    }
}

/// **A place that opens reads the level of those it holds**, once, and no other when it holds
/// none, though others are away.
#[test]
fn an_opening_reads_a_level_only_for_its_guests() {
    for (path, expected) in [(TOWN, [1, 1, 0]), (CAVE, [0, 0, 1])] {
        let mut journey = in_two_places();
        for name in ["Tree 1", "Tree 2"] {
            let tree = journey.the_one_of(zone_of_level(WOOD), name);
            carry(&mut journey, tree, Some(zone_of_level(TOWN)));
        }
        journey.arrive(CAVE);
        for left in [WOOD, TOWN, CAVE] {
            journey.leave(left);
        }
        let levels = Reading::of(&journey);
        let (hub, stamps) = (journey.engine.hub(), journey.engine.library());
        let zone = zone_of_level(path);

        let ticket = hub.open_zone(journey.world(), zone, asset(path), levels.clone(), stamps);
        journey.settle();

        journey.engine.assert_landed(ticket.expect("it was left"));
        let read = levels.take([WOOD, TOWN, CAVE].map(asset));
        assert_eq!(read, expected, "{path}");
    }
}

/// **A stamp and a level both edited reach a player laid from the stamp**: each its own value,
/// the level's where both say one; what the player did is kept.
#[test]
fn a_stamp_and_a_level_edited_both_reach_the_player() {
    for is_wood_left in [false, true] {
        let context = format!("the wood left: {is_wood_left}");
        let project = StampedProject::new();
        let form = [
            project.turret.root,
            project.turret.barrel,
            project.turret.sight,
        ];
        let body = edited(&project.turret.record, |world| {
            let body = world.entity_with_id(form[0]).expect("the root");
            make_traveller(world, body, "player");
        });
        project.write(TURRET, &stamp_bytes(&body));
        let mut journey = Journey::over(project);
        let stamps = journey.stamps(TURRET);
        let mut in_the_level = None;
        journey.levels.author_with(WOOD, stamps.clone(), |world| {
            let laid = lay_stamp(world, asset(TURRET), &*stamps).expect("it is laid");
            in_the_level = world.persistent_id(laid);
        });
        let in_the_level = in_the_level.expect("the root lives");
        journey.arrive(WOOD);
        let player = journey.the("Turret");
        journey.walk(player, 40.0);
        if is_wood_left {
            journey.leave(WOOD);
        }
        let file = save(&mut journey, None);
        let with = (stamps, SerializationGoal::EditorInterchange);
        edit_with(&journey.levels, WOOD, with, |world| {
            rename(world, PersistentId::within(in_the_level, form[1]), "Oaken");
        });
        let stamp = SceneFile::from_bytes(&journey.project.read(TURRET)).expect("a file");
        let stamp = read_scene_file(&stamp).expect("it reads");
        let newer = edited(&stamp, |world| {
            rename(world, form[1], "Long barrel");
            rename(world, form[2], "Mk2");
        });
        journey.project.write(TURRET, &stamp_bytes(&newer));

        let (again, report) = reloaded(&journey, &file, None);

        assert_eq!(report.entries, [], "{context}");
        let player = traveller("player");
        let parts = [form[1], form[2]].map(|part| PersistentId::within(player, part));
        let names = parts.map(|part| name_of(&again, part));
        assert_eq!(names, ["Oaken", "Mk2"], "{context}");
        assert_eq!(again.x(live(&again, player)), 40.0, "{context}");
        assert_eq!(again.engine.world.entity_count(), 3, "{context}");
        assert_eq!(again.engine.imprint_problems(), [], "{context}");
    }
}
