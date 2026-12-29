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

//! A traveller hanging from a thing of a zone stands where it stood once let off.

use khora_core::ecs::entity::EntityId;
use khora_core::math::{Quaternion, Vec3};
use khora_data::ecs::{Children, Parent, Transform};

use super::rig::{make_traveller, placed, put, stand, zone_of_level, Journey};

const HARBOUR: &str = "levels/harbour.kscene";
const SEA: &str = "levels/sea.kscene";

/// Asserts `entity` hangs from nothing and stands at `there`, of no zone.
#[track_caller]
fn assert_let_off(journey: &Journey, entity: EntityId, there: Vec3) {
    let world = &journey.engine.world;
    assert!(
        world.get::<Parent>(entity).is_none(),
        "it hangs from nothing"
    );
    assert_eq!(world.zone_of(entity), None);
    let here = world.get::<Transform>(entity).expect("placed").translation;
    assert!((here - there).length() < 1e-3, "{here:?}, not {there:?}");
}

/// **A player on a zone's boat stays as the boat leaves**, standing where it stood.
#[test]
fn a_player_on_a_zones_boat_stays_as_the_boat_leaves() {
    let mut journey = Journey::new();
    journey.levels.author(HARBOUR, |world| {
        let boat = put(world, 1, "Boat", 10.0);
        let turned = Quaternion::from_axis_angle(Vec3::Y, std::f32::consts::FRAC_PI_2);
        let place = Transform::new(Vec3::new(10.0, 0.0, 0.0), turned, Vec3::ONE * 2.0);
        assert!(world.set_component(boat, place));
    });
    let player = stand(journey.world(), "Player", 0.0);
    make_traveller(journey.world(), player, "player");
    let bag = stand(journey.world(), "Bag", 0.5);
    assert!(journey.world().set_parent(bag, Some(player)));
    journey.arrive(HARBOUR);
    let boat = journey.the("Boat");
    journey.walk(player, 3.0);
    assert!(journey.world().set_parent(player, Some(boat)));
    journey.frame();

    journey.leave(HARBOUR);

    assert_eq!(journey.the("Player"), player);
    // Three along x, on a boat twice its size that looks along x.
    assert_let_off(&journey, player, Vec3::new(10.0, 0.0, -6.0));
    assert_eq!(journey.the("Bag"), bag);
    let world = &journey.engine.world;
    assert_eq!(world.get::<Children>(player).expect("a bag").0, [bag]);
    assert_eq!(world.entity_count(), 2);
    journey.arrive(HARBOUR);
    let boat = journey.the("Boat");
    let aboard = journey.engine.world.get::<Children>(boat);
    assert!(aboard.is_none_or(|aboard| aboard.0.is_empty()));
    assert_let_off(&journey, player, Vec3::new(10.0, 0.0, -6.0));
}

/// **A player in a folder of its level lands where it stood**, and the folder stays.
#[test]
fn a_player_in_a_folder_lands_where_it_stood() {
    let mut journey = Journey::new();
    journey.levels.author(SEA, |world| {
        let folder = put(world, 1, "Folder", 100.0);
        let player = put(world, 2, "Player", 7.0);
        make_traveller(world, player, "player");
        assert!(world.set_parent(player, Some(folder)));
    });

    journey.arrive(SEA);

    assert_let_off(&journey, journey.the("Player"), Vec3::new(107.0, 0.0, 0.0));
    let folder = journey.the("Folder");
    assert_eq!(journey.x(folder), 100.0);
    let world = &journey.engine.world;
    assert_eq!(world.zone_of(folder), Some(zone_of_level(SEA)));
}

/// **A thing put under the player and taken off again is of the active zone.**
#[test]
fn a_thing_dropped_by_the_player_is_of_the_active_zone() {
    let mut journey = Journey::with_woods(&[HARBOUR, SEA]);
    let player = stand(journey.world(), "Player", 0.0);
    make_traveller(journey.world(), player, "player");
    journey.arrive(HARBOUR);
    let stick = journey.the("Tree 1");
    assert!(journey.world().set_parent(stick, Some(player)));
    assert_eq!(journey.engine.world.zone_of(stick), None);
    journey.leave(HARBOUR);
    journey.arrive(SEA);

    assert!(journey.world().set_parent(stick, None));
    let place = placed(8.0);
    assert!(journey.world().set_component(stick, place));

    assert_eq!(
        journey.engine.world.zone_of(stick),
        Some(zone_of_level(SEA))
    );
    journey.leave(SEA);
    assert!(journey.called("Tree 1").is_empty(), "it stays there");
    journey.arrive(SEA);
    let mut found: Vec<f32> = (journey.called("Tree 1").into_iter())
        .map(|one| journey.x(one))
        .collect();
    found.sort_by(f32::total_cmp);
    assert_eq!(found, [1.0, 8.0], "beside the sea's own");
}
