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

//! What hangs from one that left its level: what an author puts there comes along, what the
//! player threw out does not come back, and who hangs from whom.

use khora_core::ecs::{PersistentId, ZoneId};
use khora_data::ecs::World;

use super::authors::{
    above, arrive_told, authored, beneath, carry, known_in, live, name_of, put_player, reloaded,
    retitle, traveller,
};
use super::rig::{put, zone_of_level, Journey};
use super::saved::{assert_same_game, save};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// Which places are left as a game is saved.
const LEFT: [&[&str]; 4] = [&[], &[WOOD], &[TOWN], &[WOOD, TOWN]];

/// Puts the entity `n` of a level, called `name`, under the one it calls `parent`.
fn put_under(world: &mut World, n: u64, name: &str, parent: u64) {
    let one = put(world, n, name, n as f32);
    let parent = authored(world, parent);
    assert!(world.set_parent(one, Some(parent)));
}

/// Returns what the entity `n` that hangs from the wood's player is known by.
fn carried(n: u64) -> PersistentId {
    PersistentId::within(traveller("player"), PersistentId::authored(n))
}

/// Returns a game in a wood and a town, the wood's holding what `build` puts beside a player, 9,
/// with a bag, 10, and a crate, 20.
fn with_a_bag(build: impl FnOnce(&mut World)) -> Journey {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    journey.levels.edit(WOOD, |world| {
        put_player(world);
        put_under(world, 10, "Bag", 9);
        put(world, 20, "Crate", 20.0);
        build(world);
    });
    for path in [WOOD, TOWN] {
        journey.arrive(path);
    }
    journey
}

/// Takes the wood's crate, with what hangs from it, to the town.
fn take_the_crate(journey: &mut Journey) {
    let taken = journey.the("Crate");
    carry(journey, taken, Some(zone_of_level(TOWN)));
}

/// Fails unless the one entity called `name` is known as `known`, of `zone`, under `parent`.
#[track_caller]
fn assert_at(
    journey: &Journey,
    (name, known): (&str, PersistentId),
    zone: Option<ZoneId>,
    parent: Option<PersistentId>,
    context: &str,
) {
    let one = live(journey, known);
    assert_eq!(journey.called(name), [one], "{context}: one `{name}`");
    assert_eq!(journey.engine.world.zone_of(one), zone, "{context}: {name}");
    let parent = parent.map(|parent| live(journey, parent));
    assert_eq!(above(journey, one), parent, "{context}: {name}");
}

/// **What an author puts in the player's bag, or on a crate taken elsewhere, is there**, once:
/// not again at the next load, nor where the level has it.
#[test]
fn what_a_patch_puts_in_the_players_bag_is_there() {
    let town = Some(zone_of_level(TOWN));
    for left in LEFT {
        let context = format!("{left:?} left");
        let mut journey = with_a_bag(|_| {});
        take_the_crate(&mut journey);
        for path in left {
            journey.leave(path);
        }
        let mut file = save(&mut journey, None);
        journey.levels.edit(WOOD, |world| {
            put_under(world, 11, "Map", 10);
            put_under(world, 12, "Pin", 11);
            put_under(world, 21, "Nest", 20);
        });

        for round in 0..2 {
            let context = format!("{context}, load {round}");
            let (mut again, report) = reloaded(&journey, &file, None);
            assert_eq!(report.entries, [], "{context}");
            file = save(&mut again, None);
            for path in left {
                let report = arrive_told(&mut again, path);
                assert_eq!(report.entries, [], "{context}, opening {path}");
            }

            for (one, zone, parent) in [
                (("Map", carried(11)), None, carried(10)),
                (("Pin", carried(12)), None, carried(11)),
                (("Nest", known_in(WOOD, 21)), town, known_in(WOOD, 20)),
            ] {
                assert_at(&again, one, zone, Some(parent), &context);
            }
            assert_eq!(again.engine.world.entity_count(), 12, "{context}");
            assert_eq!(again.x(again.the("Map")), 11.0, "{context}");
        }
    }
}

/// **What the player threw out of the bag, destroyed or gave does not come back**, patch after
/// patch: what an author changes of it reaches it where it lies.
#[test]
fn what_was_taken_out_of_the_bag_does_not_come_back() {
    let town = Some(zone_of_level(TOWN));
    for is_wood_left in [false, true] {
        let mut journey = with_a_bag(|world| {
            for (n, name) in [(11, "Letter"), (12, "Coin"), (13, "Map"), (14, "Ring")] {
                put_under(world, n, name, 10);
            }
            put_under(world, 21, "Straw", 20);
            put_under(world, 22, "Lid", 20);
        });
        take_the_crate(&mut journey);
        for name in ["Letter", "Straw"] {
            let burnt = journey.the(name);
            assert!(journey.world().despawn(burnt));
        }
        let coin = journey.the("Coin");
        carry(&mut journey, coin, town);
        let map = journey.the("Map");
        let tree = known_in(TOWN, 3);
        let given_to = live(&journey, tree);
        assert!(journey.world().set_parent(map, Some(given_to)));
        if is_wood_left {
            journey.leave(WOOD);
        }

        for patch in ["first", "second", "third"] {
            let context = format!("the wood left: {is_wood_left}, {patch}");
            let file = save(&mut journey, None);
            let name = |what: &str| format!("{what}, {patch}");
            journey.levels.edit(WOOD, |world| {
                let all = [(11, "Letter"), (12, "Coin"), (13, "Map"), (14, "Ring")];
                for (n, what) in all.into_iter().chain([(21, "Straw"), (22, "Lid")]) {
                    retitle(world, n, &name(what));
                }
            });

            let (again, report) = reloaded(&journey, &file, None);

            assert_eq!(report.entries, [], "{context}");
            let everyone = again.engine.world.entity_count();
            assert_eq!(everyone, journey.engine.world.entity_count(), "{context}");
            for (what, known, zone, parent) in [
                ("Coin", carried(12), town, None),
                ("Map", carried(13), town, Some(tree)),
                ("Ring", carried(14), None, Some(carried(10))),
                ("Lid", known_in(WOOD, 22), town, Some(known_in(WOOD, 20))),
            ] {
                assert_at(&again, (&name(what), known), zone, parent, &context);
            }
            for gone in ["Letter", "Straw"] {
                assert!(again.called(&name(gone)).is_empty(), "{context}: {gone}");
            }
            journey = again;
        }
        if is_wood_left {
            journey.arrive(WOOD);
            assert!(journey.called("Letter, third").is_empty());
            assert!(journey.called("Straw, third").is_empty());
            assert_eq!(journey.called("Coin, third").len(), 1);
        }
    }
}

/// **One that stays while its parent leaves is still its level's, and one that leaves while its
/// parent stays is reached where it went**: neither is put back under the other.
#[test]
fn a_child_and_its_parent_parted_are_each_reached() {
    let [wood, town] = [WOOD, TOWN].map(|path| Some(zone_of_level(path)));
    let [crate_, lid] = [20, 21].map(|n| known_in(WOOD, n));
    for is_the_parent_gone in [true, false] {
        for left in LEFT {
            let context = format!("the parent gone: {is_the_parent_gone}, {left:?} left");
            let mut journey = with_a_bag(|world| put_under(world, 21, "Lid", 20));
            let parted = live(&journey, lid);
            assert!(journey.world().set_parent(parted, None));
            let taken = if is_the_parent_gone { crate_ } else { lid };
            let taken = live(&journey, taken);
            carry(&mut journey, taken, town);
            for path in left {
                journey.leave(path);
            }
            let mut file = save(&mut journey, None);
            journey.levels.edit(WOOD, |world| {
                retitle(world, 20, "Chest");
                retitle(world, 21, "Cover");
            });

            for _ in 0..2 {
                let (mut again, _) = reloaded(&journey, &file, None);
                file = save(&mut again, None);
                for path in left {
                    again.arrive(path);
                }

                let zones = if is_the_parent_gone {
                    [town, wood]
                } else {
                    [wood, town]
                };
                let both = [("Chest", crate_), ("Cover", lid)];
                for (one, zone) in both.into_iter().zip(zones) {
                    assert_at(&again, one, zone, None, &context);
                    assert_eq!(beneath(&again, live(&again, one.1)), []);
                }
            }
        }
    }
}

/// **Who hangs from whom among those that left follows the author**, where the player hung
/// nothing: a lantern hung from the bag instead of the player.
#[test]
fn an_author_who_hangs_it_from_the_bag_is_followed() {
    for is_wood_left in [false, true] {
        let mut journey = with_a_bag(|world| put_under(world, 11, "Lantern", 9));
        if is_wood_left {
            journey.leave(WOOD);
        }
        let file = save(&mut journey, None);
        journey.levels.edit(WOOD, |world| {
            let [lantern, bag] = [11, 10].map(|n| authored(world, n));
            assert!(world.set_parent(lantern, Some(bag)));
        });

        let (mut again, _) = reloaded(&journey, &file, None);

        let [player, bag, lantern] =
            [traveller("player"), carried(10), carried(11)].map(|one| live(&again, one));
        assert_eq!(beneath(&again, player), [bag], "left: {is_wood_left}");
        assert_eq!(beneath(&again, bag), [lantern], "left: {is_wood_left}");
        assert_eq!(above(&again, lantern), Some(bag), "left: {is_wood_left}");
        let file = save(&mut again, None);
        let (mut last, report) = reloaded(&again, &file, None);
        assert_eq!(report.entries, []);
        assert_same_game(&mut last, &mut again, "hung from the bag");
    }
}

/// **A bag taken from the player stays taken**, though the author changes both.
#[test]
fn a_bag_the_player_gave_away_is_not_hung_back() {
    let mut journey = with_a_bag(|_| {});
    let bag = live(&journey, carried(10));
    let tree = live(&journey, known_in(TOWN, 3));
    assert!(journey.world().set_parent(bag, Some(tree)));
    journey.leave(WOOD);
    let file = save(&mut journey, None);
    journey.levels.edit(WOOD, |world| {
        retitle(world, 9, "Hero");
        retitle(world, 10, "Satchel");
    });

    let (again, _) = reloaded(&journey, &file, None);

    assert_eq!(name_of(&again, traveller("player")), "Hero");
    let town = Some(zone_of_level(TOWN));
    let satchel = ("Satchel", carried(10));
    assert_at(&again, satchel, town, Some(known_in(TOWN, 3)), "given");
    assert_eq!(beneath(&again, again.the("Hero")), []);
}
