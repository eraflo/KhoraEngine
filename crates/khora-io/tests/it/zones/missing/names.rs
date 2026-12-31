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

//! What names one that is missing, and what one that is missing names.

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::ZoneId;
use khora_data::ecs::Dormant;

use super::super::authors::live;
use super::super::references::{aim_at, aimed_at};
use super::super::rig::{stand, zone_of_level, Journey};
use super::super::saved::{one_of, save, HOUSE};
use super::{
    assert_dormant, assert_whole_once_back, both, give, going_without, known, part, playing_in,
    DUNGEON, SWORD, TOWN, WOOD,
};

/// Entities enough, asleep, for the ids no one names to be looked for: past 4,096.
const CROWD: usize = 4_500;

/// Returns whom the one entity called `name` of `zone` aims at, and whether they sleep.
#[track_caller]
fn aim_of(journey: &Journey, zone: Option<ZoneId>, name: &str) -> (EntityId, bool) {
    let world = &journey.engine.world;
    let whom = aimed_at(world, one_of(journey, zone, name));
    assert_ne!(world.contains(whom), world.is_asleep(whom), "`{name}`");
    (whom, world.is_asleep(whom))
}

/// **Who names one that is missing still does**: from the game, a place open or one left, towards
/// a root, a part, or an entity of a missing level. One dormant is named awake, the others asleep.
#[test]
fn a_name_towards_what_is_missing_is_kept() {
    let mut journey = playing_in(HOUSE);
    let crate_ = journey.the("Crate");
    let sword = give(&mut journey, SWORD, crate_);
    for path in [TOWN, WOOD, DUNGEON] {
        journey.arrive(path);
    }
    let [town, wood, dungeon] = [TOWN, WOOD, DUNGEON].map(|path| Some(zone_of_level(path)));
    let lantern = journey.the("Lantern");
    let [gem, bulb] = [sword, lantern].map(|root| part(&journey, root, "Gem"));
    let door = one_of(&journey, dungeon, "Tree 1");
    let named = [
        (None, [sword, gem, door]),
        (wood, [lantern, bulb, door]),
        (town, [sword, gem, lantern]),
    ];
    for (zone, whom) in named {
        for (name, whom) in ["Tree 1", "Tree 2", "Tree 3"].into_iter().zip(whom) {
            let holder = one_of(&journey, zone, name);
            aim_at(journey.world(), holder, whom);
        }
    }
    journey.leave(TOWN);
    let sword = known(&journey, sword);
    let file = save(&mut journey, Some(HOUSE));

    let games = both(&journey, &file, HOUSE, |game| {
        let tree = one_of(game, None, "Tree 1");
        game.walk(tree, 50.0);
    });

    let there = &games[0];
    let sword = assert_dormant(there, sword, SWORD);
    assert_eq!(aim_of(there, None, "Tree 1"), (sword, false));
    for name in ["Tree 2", "Tree 3"] {
        assert!(aim_of(there, None, name).1, "`{name}` of the house");
    }
    for name in ["Tree 1", "Tree 2", "Tree 3"] {
        assert!(aim_of(there, wood, name).1, "`{name}` of the wood");
    }
    // Two that name the same missing one agree.
    assert_eq!(aim_of(there, None, "Tree 3"), aim_of(there, wood, "Tree 3"));
    assert_whole_once_back(&journey, games, HOUSE, "named");
}

/// A game whose crate holds a sword of the mod: its root, its gem and a charm hung from it aim at
/// the player, at the town's third tree, left, and at the house's.
fn a_sword_that_aims() -> (Journey, [EntityId; 2]) {
    let mut journey = playing_in(HOUSE);
    let crate_ = journey.the("Crate");
    let sword = give(&mut journey, SWORD, crate_);
    let gem = part(&journey, sword, "Gem");
    let charm = stand(journey.world(), "Charm", 7.0);
    assert!(journey.world().set_parent(charm, Some(sword)));
    journey.arrive(TOWN);
    let player = journey.the("Player");
    let [asleep, near] = [Some(zone_of_level(TOWN)), None].map(|z| one_of(&journey, z, "Tree 3"));
    for (holder, whom) in [(sword, player), (gem, asleep), (charm, near)] {
        aim_at(journey.world(), holder, whom);
    }
    journey.leave(TOWN);
    (journey, [sword, charm])
}

/// **Whom a dormant one names is named still**, there or asleep in a place left.
#[test]
fn a_dormant_one_names_whom_it_did() {
    let (mut journey, dormant) = a_sword_that_aims();
    let [sword, charm] = dormant.map(|one| known(&journey, one));
    let file = save(&mut journey, Some(HOUSE));

    let games = both(&journey, &file, HOUSE, |game| {
        let player = game.the("Player");
        game.walk(player, 50.0);
    });

    let there = &games[0];
    let world = &there.engine.world;
    let named_by = |known| {
        let dormant = world.get::<Dormant>(live(there, known));
        dormant.expect("it is dormant").names.clone()
    };
    let by_the_sword = named_by(sword);
    assert!(by_the_sword.contains(&there.the("Player")));
    let asleep = by_the_sword.iter().filter(|one| world.is_asleep(**one));
    assert_eq!(asleep.count(), 1, "the town's tree: {by_the_sword:?}");
    assert!(named_by(charm).contains(&one_of(there, None, "Tree 3")));
    assert_whole_once_back(&journey, games, HOUSE, "aiming");
}

/// **One asleep that a dormant one alone names is not let go**: a search finds the others of its
/// place named by no one, and it comes back as itself.
#[test]
fn one_asleep_that_a_dormant_one_names_is_not_let_go() {
    let (mut journey, _) = a_sword_that_aims();
    let file = save(&mut journey, Some(HOUSE));
    let (mut there, _) = going_without(&journey, &file, HOUSE);
    let town = zone_of_level(TOWN);
    there.arrive(TOWN);
    let [unnamed, named] = ["Tree 2", "Tree 3"].map(|name| there.the_one_of(town, name));
    there.world().set_active_zone(Some(town));
    for _ in 0..CROWD {
        there.world().spawn(());
    }
    there.leave(TOWN);
    there.settle();

    assert!(there.sweeps_run > 0, "the ids no one names are searched");
    let world = &there.engine.world;
    assert!(!world.is_asleep(unnamed), "no one names it");
    assert!(world.is_asleep(named), "the sword's gem names it");
    there.arrive(TOWN);
    assert_eq!(there.the_one_of(town, "Tree 3"), named);
}
