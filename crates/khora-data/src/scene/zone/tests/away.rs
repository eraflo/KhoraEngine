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

//! Whom an opening brings that is away from its level at once: the travellers, with what hangs
//! from them.

use super::*;

/// A level holding a tree, 1, and a player, 2, with a bag, 3, beneath it.
fn with_player() -> SceneRecord {
    level(|world| {
        put(world, 1, "Tree", 1.0);
        let player = put(world, 2, "Player", 2.0);
        let bag = put(world, 3, "Bag", 0.5);
        make_traveller(world, player, "player");
        assert!(world.set_parent(bag, Some(player)));
    })
}

/// **An opening says who travels of those it brings**, by the zone and the level they came
/// from: the player and its bag, and none of those that stay.
#[test]
fn an_opening_says_whom_it_brings_that_travels() {
    let mut trip = Trip::default();
    let player = PersistentId::named("traveller:player");
    let read = trip.try_prepare(zone(1), &with_player(), None);
    let (prepared, _) = read.expect("the level reads");

    let [away] = prepared.away() else {
        panic!("one part, not {:?}", prepared.away());
    };

    assert_eq!(away.home, Some(zone(1)));
    assert_eq!(away.level, AssetUUID::new_v5(LEVEL));
    let party = [player, PersistentId::within(player, id(3))];
    assert_eq!(away.ids, BTreeSet::from(party));
    prepared.abandon(&mut trip.world);
}

/// **A player already met is not told as brought**, nor is anyone by a level none travels in.
#[test]
fn an_opening_that_brings_no_traveller_says_no_one() {
    let mut trip = Trip::default();
    trip.had.insert(PersistentId::named("traveller:player"));
    let trees = level(|world| {
        put(world, 1, "Tree", 1.0);
    });
    for record in [with_player(), trees] {
        let (prepared, _) = trip.try_prepare(zone(1), &record, None).expect("reads");

        assert_eq!(prepared.away(), []);
        prepared.abandon(&mut trip.world);
    }
}
