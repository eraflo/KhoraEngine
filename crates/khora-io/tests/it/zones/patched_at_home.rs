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

//! One brought or taken away that lies in the very place it came from again: what its author
//! changes reaches it there.

use khora_core::ecs::PersistentId;

use super::authors::{
    arrive_told, authored, carry, kept_away, known_in, live, name_of, put_player, reloaded,
    retitle, traveller,
};
use super::rig::{put, zone_of_level, Journey};
use super::saved::save;

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// **A bag the player let fall in the wood that brought both still follows its author**, once the
/// wood was left: the wood's sheet draws it, its level does not hold it as one of the place.
#[test]
fn a_bag_let_fall_where_it_was_brought_is_reached() {
    let bag = PersistentId::within(traveller("player"), PersistentId::authored(10));
    for is_wood_left in [false, true] {
        let mut journey = Journey::with_woods(&[WOOD]);
        journey.levels.edit(WOOD, |world| {
            let player = put_player(world);
            let bag = put(world, 10, "Bag", 0.5);
            assert!(world.set_parent(bag, Some(player)));
        });
        journey.arrive(WOOD);
        let fallen = live(&journey, bag);
        carry(&mut journey, fallen, Some(zone_of_level(WOOD)));
        if is_wood_left {
            journey.leave(WOOD);
        }
        let file = save(&mut journey, None);
        journey
            .levels
            .edit(WOOD, |world| retitle(world, 10, "Satchel"));

        let (mut again, _) = reloaded(&journey, &file, None);
        if is_wood_left {
            again.arrive(WOOD);
        }

        let context = format!("the wood left: {is_wood_left}");
        assert!(kept_away(&file).contains(&bag), "{context}");
        assert_eq!(name_of(&again, bag), "Satchel", "{context}");
    }
}

/// **A crate its author took out, then put back, while it was away and home again is caught up**:
/// where the player put it, as its author has it, nothing told.
#[test]
fn a_crate_home_before_its_author_puts_it_back_is_reached() {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    for path in [WOOD, TOWN] {
        journey.arrive(path);
    }
    let known = known_in(WOOD, 1);
    let tree = live(&journey, known);
    carry(&mut journey, tree, Some(zone_of_level(TOWN)));
    journey.leave(WOOD);
    let whole = journey.levels.read(WOOD);
    journey.levels.edit(WOOD, |world| {
        let tree = authored(world, 1);
        assert!(world.despawn(tree));
    });
    journey.arrive(WOOD);
    carry(&mut journey, tree, Some(zone_of_level(WOOD)));
    journey.walk(tree, 10.0);
    journey.leave(WOOD);
    journey.levels.write(WOOD, whole);
    journey.levels.edit(WOOD, |world| retitle(world, 1, "Oak"));

    let report = arrive_told(&mut journey, WOOD);

    assert_eq!(name_of(&journey, known), "Oak");
    assert_eq!(journey.x(live(&journey, known)), 10.0);
    assert_eq!(report.entries, []);
}
