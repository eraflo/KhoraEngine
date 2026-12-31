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

//! What stands for an imprint whose stamp is missing: it goes where its bearer goes, dies with
//! it, and may change hands.

use khora_core::ecs::PersistentId;
use khora_core::scene::SceneFile;

use super::super::authors::{above, live};
use super::super::rig::{zone_of_level, Journey};
use super::super::saved::{one_of, save, HOUSE};
use super::{
    assert_dormant, assert_whole_once_back, author_with_a, both, dormant_in, give, known, missing,
    part, playing_in, start, try_load_without, with_the_mod, without_the_mod, RACK, SWORD, TOWN,
};
use crate::stamped_project::asset;

/// What is played, and the name of it.
type Case<'c> = (&'c str, &'c dyn Fn(&mut Journey));

/// Returns a game whose crate holds a sword of the mod, a town open; its save, and the sword.
fn with_a_sword_in_a_crate() -> (Journey, SceneFile, PersistentId) {
    let mut journey = playing_in(HOUSE);
    let crate_ = journey.the("Crate");
    let sword = give(&mut journey, SWORD, crate_);
    let stem = part(&journey, sword, "Stem");
    journey.walk(stem, 22.0);
    journey.walk(sword, 5.0);
    journey.arrive(TOWN);
    let file = save(&mut journey, Some(HOUSE));
    let sword = known(&journey, sword);
    (journey, file, sword)
}

/// Moves the crate to the town.
fn to_the_town(game: &mut Journey) {
    let crate_ = game.the("Crate");
    let town = Some(zone_of_level(TOWN));
    assert!(game.world().move_to_zone(crate_, town));
}

/// Destroys the crate, and all it holds.
fn destroy_the_crate(game: &mut Journey) {
    let crate_ = game.the("Crate");
    assert!(game.world().despawn_subtree(crate_) > 0);
}

/// **A dormant one goes where its bearer goes**, one still: to another place, out with it and
/// back, and back over a checkpoint. Saved from there, it wakes there.
#[test]
fn a_dormant_one_goes_where_its_bearer_goes() {
    let (journey, file, sword) = with_a_sword_in_a_crate();
    let cases: [Case; 5] = [
        ("to a town", &to_the_town),
        ("a town left", &|game| {
            to_the_town(game);
            game.leave(TOWN);
        }),
        ("a town left and found again", &|game| {
            to_the_town(game);
            game.leave(TOWN);
            game.arrive(TOWN);
        }),
        ("back from its end", &|game| {
            game.lay_a_checkpoint();
            destroy_the_crate(game);
            game.go_back();
        }),
        ("back from a town left", &|game| {
            game.lay_a_checkpoint();
            to_the_town(game);
            game.leave(TOWN);
            game.go_back();
        }),
    ];
    for (case, play) in cases {
        let games = both(&journey, &file, HOUSE, play);
        let there = &games[0];
        let zones = [None, Some(zone_of_level(TOWN))];
        let dormant: Vec<_> = zones.map(|zone| dormant_in(there, zone)).concat();
        if case == "a town left" {
            assert_eq!(dormant, [], "{case}");
        } else {
            let asleep = assert_dormant(there, sword, SWORD);
            assert_eq!(dormant, [asleep], "{case}");
            assert_eq!(above(there, asleep), Some(there.the("Crate")), "{case}");
        }
        assert_whole_once_back(&journey, games, HOUSE, case);
    }
}

/// **A dormant one dies with its bearer**, or alone: it does not come back with the mod, which
/// the game needs no more.
#[test]
fn a_dormant_one_dies_with_its_bearer() {
    let (journey, file, sword) = with_a_sword_in_a_crate();
    let cases: [Case; 3] = [
        ("its bearer", &destroy_the_crate),
        ("itself", &|game| {
            let sword = live(game, sword);
            assert!(game.world().despawn_subtree(sword) > 0);
        }),
        ("its bearer, elsewhere", &|game| {
            to_the_town(game);
            game.leave(TOWN);
            game.arrive(TOWN);
            destroy_the_crate(game);
        }),
    ];
    for (case, play) in cases {
        let mut games = both(&journey, &file, HOUSE, play);

        let since = save(&mut games[0], Some(HOUSE));

        let mut again = without_the_mod(&journey);
        let read = try_load_without(&mut again, &since, HOUSE, &[]);
        let read = read.unwrap_or_else(|error| panic!("{case}: nothing is missing: {error}"));
        assert!(read.is_clean(), "{case}: {read:?}");
        assert_eq!(again.engine.live(sword), None, "{case}");
        assert_whole_once_back(&journey, games, HOUSE, case);
    }
}

/// **A dormant one put in other hands is there once awake**: the bag, a tree of its place or of
/// another, or no one's.
#[test]
fn a_dormant_one_moved_to_another_hand_stays_there() {
    let (journey, file, sword) = with_a_sword_in_a_crate();
    let hand = |game: &mut Journey, bearer| {
        let sword = live(game, sword);
        assert!(game.world().set_parent(sword, bearer));
    };
    let cases: [Case; 4] = [
        ("the bag", &|game| {
            let bag = game.the("Bag");
            hand(game, Some(bag));
        }),
        ("a tree of the house", &|game| {
            let tree = one_of(game, None, "Tree 1");
            hand(game, Some(tree));
        }),
        ("a tree of the town", &|game| {
            let tree = one_of(game, Some(zone_of_level(TOWN)), "Tree 1");
            hand(game, Some(tree));
        }),
        ("no one's", &|game| hand(game, None)),
    ];
    for (case, play) in cases {
        let games = both(&journey, &file, HOUSE, play);
        let [there, all_along] = &games;
        let held_by = |game: &Journey| above(game, live(game, sword)).map(|one| known(game, one));
        assert_eq!(held_by(there), held_by(all_along), "{case}");
        assert_dormant(there, sword, SWORD);
        assert_whole_once_back(&journey, games, HOUSE, case);
    }
}

/// **A stamp that holds a missing one is missing with it**: nothing of a rack is there without its
/// sword, the one a level holds or the one made in play, and the sword alone is asked for.
#[test]
fn a_stamp_that_holds_a_missing_one_is_missing_too() {
    let journey = with_the_mod();
    author_with_a(&journey, TOWN, RACK);
    let mut journey = start(journey, HOUSE);
    journey.arrive(TOWN);
    let town = Some(zone_of_level(TOWN));
    let crate_ = journey.the("Crate");
    let authored = journey.the("Rack");
    let made = give(&mut journey, RACK, crate_);
    for (rack, x) in [(authored, 30.0), (made, 40.0)] {
        journey.walk(rack, x);
        for (of_it, by) in [("Shelf", 1.0), ("Gem", 2.0)] {
            let one = part(&journey, rack, of_it);
            journey.walk(one, x + by);
        }
    }
    let made = known(&journey, made);
    let file = save(&mut journey, Some(HOUSE));
    let mut refused = without_the_mod(&journey);
    assert_eq!(missing(&mut refused, &file, HOUSE, &[]), [asset(SWORD)]);

    let games = both(&journey, &file, HOUSE, |game| {
        let tree = one_of(game, town, "Tree 1");
        game.walk(tree, 50.0);
    });

    let there = &games[0];
    let asleep = assert_dormant(there, made, SWORD);
    assert_eq!(dormant_in(there, None), [asleep]);
    assert_eq!(dormant_in(there, town).len(), 1);
    for name in ["Rack", "Shelf", "Sword", "Gem"] {
        assert!(there.called(name).is_empty(), "{name}");
    }
    assert_whole_once_back(&journey, games, HOUSE, "the racks");
}
