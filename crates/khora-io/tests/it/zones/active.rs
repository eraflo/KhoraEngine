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

//! Which of the zones open is the active one, whose the things made are.

use khora_core::ecs::ZoneId;

use super::rig::{stand, zone_of_level, Journey};

const LEVELS: [&str; 3] = [
    "levels/wood.kscene",
    "levels/town.kscene",
    "levels/cave.kscene",
];

/// Returns the active zone, and checks an entity made now is of it.
#[track_caller]
fn active(journey: &mut Journey) -> Option<ZoneId> {
    let active = journey.engine.world.active_zone();
    let made = stand(journey.world(), "Made", 0.0);
    assert_eq!(journey.engine.world.zone_of(made), active);
    assert!(journey.world().despawn(made));
    active
}

/// **The first zone to open is the active one, and the oldest open takes its place** once
/// closed; the game does once none is.
#[test]
fn the_active_zone_follows_what_is_open() {
    let mut journey = Journey::with_woods(&LEVELS);
    let [wood, town, cave] = LEVELS.map(zone_of_level);
    assert_eq!(active(&mut journey), None);
    for path in LEVELS {
        journey.arrive(path);
        assert_eq!(active(&mut journey), Some(wood), "the first stays it");
    }

    journey.leave_zone(wood);
    assert_eq!(active(&mut journey), Some(town));
    journey.arrive(LEVELS[0]);
    assert_eq!(active(&mut journey), Some(town), "it is there already");
    journey.leave_zone(town);
    assert_eq!(
        active(&mut journey),
        Some(cave),
        "open longer than the wood"
    );
    journey.leave_zone(cave);
    assert_eq!(active(&mut journey), Some(wood));
    journey.leave_zone(wood);

    assert_eq!(active(&mut journey), None);
}

/// **Two openings filed at once land in the order filed**: the first is the active one.
#[test]
fn the_first_filed_is_the_first_active() {
    let mut journey = Journey::with_woods(&LEVELS);
    let tickets = LEVELS.map(|path| journey.open(path));
    journey.settle();

    for ticket in tickets {
        journey.engine.assert_landed(ticket);
    }
    assert_eq!(active(&mut journey), Some(zone_of_level(LEVELS[0])));
}

/// **The zone a game made active stays so** as others come and go.
#[test]
fn a_zone_the_game_chose_stays_active() {
    let mut journey = Journey::with_woods(&LEVELS);
    let [wood, town, _] = LEVELS.map(zone_of_level);
    journey.arrive(LEVELS[0]);
    journey.arrive(LEVELS[1]);
    journey.world().set_active_zone(Some(town));

    journey.arrive(LEVELS[2]);
    journey.leave_zone(wood);

    assert_eq!(active(&mut journey), Some(town));
}
