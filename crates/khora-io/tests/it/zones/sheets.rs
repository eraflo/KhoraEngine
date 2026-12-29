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

//! What a game finds again in the levels it comes back to.

use khora_core::asset::AssetUUID;
use khora_core::ecs::{PersistentId, ZoneId};
use khora_core::renderer::api::gpu_scene::Mesh;
use khora_data::ecs::{AssetRef, AudioListener, Light, Name};
use khora_io::zones::ZoneStage;

use super::rig::{placed, put, stand, zone_of_level, Journey};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";
const CAVE: &str = "levels/cave.kscene";

/// **A tree felled is felled when the game comes back**, two levels later: so is all that
/// was moved, made, put on and taken off, and the rest is as the level says.
#[test]
fn a_felled_tree_stays_felled_after_two_other_zones() {
    let mut journey = Journey::with_woods(&[WOOD, TOWN, CAVE]);
    journey.levels.edit(WOOD, |world| {
        let lamp = put(world, 4, "Lamp", 4.0);
        world.add_component(lamp, Light::point()).expect("new");
        put(world, 5, "Rock", 5.0);
    });
    let wood = zone_of_level(WOOD);
    journey.arrive(WOOD);
    let [felled, moved, marked, lamp] =
        ["Tree 1", "Tree 2", "Tree 3", "Lamp"].map(|name| journey.the_one_of(wood, name));
    assert!(journey.world().despawn(felled));
    journey.walk(moved, 20.0);
    let world = journey.world();
    world.add_component(marked, AudioListener).expect("new");
    world.remove_component::<Light>(lamp).expect("it was lit");
    let cabin = stand(world, "Cabin", 9.0);
    assert_eq!(world.zone_of(cabin), Some(wood), "made in the active zone");
    journey.leave(WOOD);

    for elsewhere in [TOWN, CAVE] {
        journey.arrive(elsewhere);
        assert!(journey.called("Cabin").is_empty());
        journey.leave(elsewhere);
    }
    journey.arrive(WOOD);

    assert!(journey.called("Tree 1").is_empty(), "it is felled");
    let [moved, marked, lamp, rock, cabin] =
        ["Tree 2", "Tree 3", "Lamp", "Rock", "Cabin"].map(|name| journey.the_one_of(wood, name));
    assert_eq!(journey.x(moved), 20.0);
    assert_eq!(journey.x(cabin), 9.0);
    let world = &journey.engine.world;
    assert!(world.get::<AudioListener>(marked).is_some());
    assert!(world.get::<Light>(lamp).is_none());
    assert_eq!(
        [marked, lamp, rock].map(|one| journey.x(one)),
        [3.0, 4.0, 5.0]
    );
    assert_eq!(world.entity_count(), 5);
}

/// **One dungeon entered under two names keeps two memories**, one for each.
#[test]
fn the_same_dungeon_twice_keeps_two_sheets() {
    let mut journey = Journey::with_woods(&[CAVE]);
    let names = ["first cave", "second cave"].map(ZoneId::named);
    for (zone, x) in names.into_iter().zip([10.0, 20.0]) {
        journey.arrive_as(zone, CAVE);
        let tree = journey.the("Tree 1");
        assert_eq!(journey.x(tree), 1.0, "nobody was in this one yet");
        journey.walk(tree, x);
        journey.leave_zone(zone);
    }

    for (zone, x) in names.into_iter().zip([10.0, 20.0]) {
        journey.arrive_as(zone, CAVE);
        assert_eq!(journey.x(journey.the("Tree 1")), x);
        assert_eq!(journey.x(journey.the("Tree 2")), 2.0);
        journey.leave_zone(zone);
    }
}

/// **Two copies of one level stand side by side**, each entity known within its own zone.
#[test]
fn two_copies_of_one_level_open_together() {
    let mut journey = Journey::with_woods(&[CAVE]);
    let zones = ["first cave", "second cave"].map(ZoneId::named);
    for zone in zones {
        journey.arrive_as(zone, CAVE);
    }
    assert_eq!(journey.engine.world.entity_count(), 6);
    let trees = zones.map(|zone| journey.the_one_of(zone, "Tree 1"));
    for (zone, tree) in zones.into_iter().zip(trees) {
        let known = PersistentId::within(zone.as_id(), PersistentId::authored(1));
        let held = journey.engine.world.persistent_id(tree);
        assert_eq!(held, Some(known), "no identity is given up");
    }

    journey.walk(trees[0], 50.0);
    journey.leave_zone(zones[0]);

    assert_eq!(journey.x(journey.the("Tree 1")), 1.0, "the other's stays");
    journey.arrive_as(zones[0], CAVE);
    let again = zones.map(|zone| journey.the_one_of(zone, "Tree 1"));
    assert_eq!(again.map(|tree| journey.x(tree)), [50.0, 1.0]);
}

/// **What happens on the frame a zone closes is kept**, up to the close.
#[test]
fn what_happens_as_a_zone_closes_is_kept() {
    let mut journey = Journey::with_woods(&[WOOD]);
    journey.arrive(WOOD);
    journey.frame();
    let [felled, moved] = ["Tree 1", "Tree 2"].map(|name| journey.the(name));
    journey.walk(moved, 7.5);
    assert!(journey.world().despawn(felled));
    stand(journey.world(), "Arrow", 6.0);
    assert!(journey.close(zone_of_level(WOOD)));
    journey.settle();

    journey.arrive(WOOD);

    assert_eq!(journey.x(journey.the("Tree 2")), 7.5);
    assert_eq!(journey.x(journey.the("Arrow")), 6.0);
    assert!(journey.called("Tree 1").is_empty());
}

/// **A zone come back to at once is the very same one**: its entities are those it had, and
/// what no file can hold is still there.
#[test]
fn closed_then_reopened_before_its_sheet_is_written() {
    let mut journey = Journey::with_woods(&[WOOD]);
    journey.sheets_wait = true;
    journey.arrive(WOOD);
    let trees = ["Tree 1", "Tree 2", "Tree 3"].map(|name| journey.the(name));
    let made = AssetRef::<Mesh>::Made(AssetUUID::new());
    let world = journey.world();
    world.add_component(trees[1], made.clone()).expect("new");
    journey.leave(WOOD);
    assert!(trees
        .iter()
        .all(|tree| !journey.engine.world.contains(*tree)));

    journey.arrive(WOOD);

    let again = ["Tree 1", "Tree 2", "Tree 3"].map(|name| journey.the(name));
    assert_eq!(again, trees);
    let world = &journey.engine.world;
    assert_eq!(world.get::<AssetRef<Mesh>>(trees[1]), Some(&made));
    assert_eq!(world.zone_of(trees[1]), Some(zone_of_level(WOOD)));
}

/// **What is done after coming back adds to what was done before**, the zone whole or not.
#[test]
fn a_zone_left_again_keeps_what_was_done_each_time() {
    for sheets_wait in [false, true] {
        let mut journey = Journey::with_woods(&[WOOD]);
        journey.sheets_wait = sheets_wait;
        for (name, x) in [("Tree 1", 10.0), ("Tree 2", 20.0), ("Tree 3", 30.0)] {
            journey.arrive(WOOD);
            let tree = journey.the(name);
            journey.walk(tree, x);
            journey.leave(WOOD);
        }

        journey.arrive(WOOD);

        let trees = ["Tree 1", "Tree 2", "Tree 3"].map(|name| journey.x(journey.the(name)));
        assert_eq!(trees, [10.0, 20.0, 30.0], "held whole: {sheets_wait}");
    }
}

/// **A zone left files its sheet**, saying how many entities it held.
#[test]
fn a_zone_left_files_its_sheet() {
    let mut journey = Journey::with_woods(&[WOOD]);
    journey.sheets_wait = true;
    journey.arrive(WOOD);

    journey.leave(WOOD);

    let filed = journey.sheets_filed();
    let [request] = filed.as_slice() else {
        panic!("one sheet is filed, not {}", filed.len());
    };
    let wood = zone_of_level(WOOD);
    assert_eq!((request.zone, request.entities), (wood, 3));
    assert!(!request.sheet.is_written());
    assert_eq!(request.sheet.write(), Ok(()));
    let written = Some(ZoneStage::Closed { problem: None });
    assert_eq!(journey.stage(wood), written);
}

/// **A thing carried off is not found where it was**: the game has one of it.
#[test]
fn a_thing_carried_off_is_not_found_twice() {
    let mut journey = Journey::with_woods(&[WOOD]);
    let hand = journey.world().spawn((placed(0.0), Name::new("Hand")));
    journey.arrive(WOOD);
    let stick = journey.the("Tree 1");
    assert!(journey.world().set_parent(stick, Some(hand)));
    journey.leave(WOOD);
    assert_eq!(journey.the("Tree 1"), stick, "it went along");

    journey.arrive(WOOD);

    assert_eq!(journey.the("Tree 1"), stick);
    assert_eq!(journey.engine.world.entity_count(), 4);
}
