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

//! What was done to an imprint whose stamp is missing, of a level or made in play: kept through
//! the saves made meanwhile.

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::ZoneId;
use khora_data::ecs::{Dormant, Light, Name};
use khora_data::scene::lay_stamp;

use super::super::rig::{put, zone_of_level, Journey};
use super::super::saved::{one_of, save, trees_and_a_lamp, HOUSE};
use super::{
    assert_whole_once_back, both, dormant_in, give, part, playing_in, reverse_children, stamps_of,
    start, with_the_mod, LANTERN, SWORD, TOWN, WOOD,
};
use crate::stamped_project::asset;

/// Something done to the imprint of that root, in that place, and the name of it.
type Stroke = (&'static str, fn(&mut Journey, EntityId, Option<ZoneId>));

/// What a player may do to an imprint and to its parts.
const STROKES: [Stroke; 8] = [
    ("nothing", |_, _, _| {}),
    ("values", |journey, root, _| {
        let [stem, gem] = ["Stem", "Gem"].map(|name| part(journey, root, name));
        journey.walk(root, 30.0);
        let world = journey.world();
        assert!(world.set_component(stem, Name::new("Mine")));
        assert!(world.set_component(gem, Light::directional()));
    }),
    ("components", |journey, root, _| {
        let [gem, strap] = ["Gem", "Strap"].map(|name| part(journey, root, name));
        let world = journey.world();
        world.add_component(strap, Light::spot()).expect("unlit");
        assert!(world.remove_component::<Light>(gem).is_ok(), "it was lit");
    }),
    ("parts destroyed", |journey, root, _| {
        let stem = part(journey, root, "Stem");
        assert_eq!(journey.world().despawn_subtree(stem), 2);
    }),
    ("parts in another order", |journey, root, _| {
        reverse_children(journey.world(), root);
    }),
    ("a part hung from another", |journey, root, _| {
        let [gem, strap] = ["Gem", "Strap"].map(|name| part(journey, root, name));
        assert!(journey.world().set_parent(gem, Some(strap)));
        journey.walk(gem, 31.0);
    }),
    ("a part hung elsewhere", |journey, root, zone| {
        let strap = part(journey, root, "Strap");
        let tree = one_of(journey, zone, "Tree 2");
        assert!(journey.world().set_parent(strap, Some(tree)));
        journey.walk(strap, 32.0);
    }),
    ("hung from a tree", |journey, root, zone| {
        let tree = one_of(journey, zone, "Tree 3");
        assert!(journey.world().set_parent(root, Some(tree)));
        journey.walk(root, 33.0);
    }),
];

/// **What was done to a lamp that is missing is kept**, whether a level holds it or the game made
/// it: values, components put on and taken off, parts destroyed, moved and put in another order.
#[test]
fn what_a_sheet_said_of_a_missing_lamp_is_kept() {
    let wood = Some(zone_of_level(WOOD));
    for (own, stamp, zone) in [
        (HOUSE, LANTERN, wood),
        (WOOD, LANTERN, None),
        (HOUSE, SWORD, None),
    ] {
        for (stroke, act) in STROKES {
            let context = format!("{stroke}: {stamp} in {zone:?}, the game in {own}");
            let mut journey = playing_in(own);
            if zone.is_some() {
                journey.arrive(WOOD);
            }
            let root = if stamp == SWORD {
                let crate_ = journey.the("Crate");
                give(&mut journey, SWORD, crate_)
            } else {
                journey.the("Lantern")
            };
            act(&mut journey, root, zone);
            let file = save(&mut journey, Some(own));

            let games = both(&journey, &file, own, |game| {
                let tree = one_of(game, zone, "Tree 1");
                game.walk(tree, 50.0);
            });

            assert!(!dormant_in(&games[0], zone).is_empty(), "{context}");
            assert_whole_once_back(&journey, games, own, &context);
        }
    }
}

/// **A lamp of a level that was destroyed stays so**, though its stamp was missing meanwhile.
#[test]
fn a_lamp_destroyed_stays_destroyed() {
    let mut journey = playing_in(HOUSE);
    journey.arrive(WOOD);
    let lantern = journey.the("Lantern");
    assert_eq!(journey.world().despawn_subtree(lantern), 4);
    let file = save(&mut journey, Some(HOUSE));

    let games = both(&journey, &file, HOUSE, |game| {
        let tree = one_of(game, Some(zone_of_level(WOOD)), "Tree 1");
        game.walk(tree, 50.0);
    });

    assert!(games[1].called("Lantern").is_empty());
    assert_whole_once_back(&journey, games, HOUSE, "destroyed");
}

/// **A lamp taken to another place is there once back**; a part of it taken off and there lacks
/// nothing, and is there meanwhile.
#[test]
fn a_lamp_taken_to_another_place_is_there_once_back() {
    let town = Some(zone_of_level(TOWN));
    for taken in ["Lantern", "Strap"] {
        for to in [None, town] {
            let context = format!("{taken} to {to:?}");
            let mut journey = playing_in(HOUSE);
            for path in [WOOD, TOWN] {
                journey.arrive(path);
            }
            let one = journey.the(taken);
            let bearer = one_of(&journey, to, "Tree 2");
            assert!(journey.world().set_parent(one, Some(bearer)));
            journey.walk(one, 34.0);
            let file = save(&mut journey, Some(HOUSE));

            let games = both(&journey, &file, HOUSE, |game| {
                let tree = one_of(game, to, "Tree 1");
                game.walk(tree, 50.0);
            });

            let there = &games[0];
            assert!(there.called("Lantern").is_empty(), "{context}");
            if taken == "Strap" {
                // Taken off its imprint, it is saved whole: nothing of it is missing.
                let strap = one_of(there, to, "Strap");
                assert_eq!(there.x(strap), 34.0, "{context}");
                let dormant = there.engine.world.get::<Dormant>(strap);
                assert!(dormant.is_none(), "{context}");
            }
            assert_whole_once_back(&journey, games, HOUSE, &context);
        }
    }
}

/// **What an author hung from a lamp that is missing comes back with it**, as the player left it.
#[test]
fn what_an_author_hung_from_a_missing_lamp_comes_back_with_it() {
    let journey = with_the_mod();
    let stamps = stamps_of(&journey, &[LANTERN]);
    journey.levels.author_with(WOOD, stamps.clone(), |world| {
        trees_and_a_lamp(world);
        let root = lay_stamp(world, asset(LANTERN), &*stamps).expect("it is laid");
        for (n, name) in [(11, "Moth"), (12, "Fly")] {
            let one = put(world, n, name, n as f32);
            assert!(world.set_parent(one, Some(root)));
        }
    });
    let mut journey = start(journey, HOUSE);
    journey.arrive(WOOD);
    let moth = journey.the("Moth");
    journey.walk(moth, 35.0);
    let file = save(&mut journey, Some(HOUSE));

    let games = both(&journey, &file, HOUSE, |_| {});

    for name in ["Moth", "Fly"] {
        assert!(
            games[0].called(name).is_empty(),
            "{name} hangs from nothing"
        );
    }
    assert_whole_once_back(&journey, games, HOUSE, "a moth on a lamp");
}
