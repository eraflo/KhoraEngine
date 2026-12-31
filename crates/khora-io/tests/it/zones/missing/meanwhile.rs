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

//! What changes while a mod is gone: what the player accepts, the mods put back, the levels and
//! the stamps their authors edit.

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_core::scene::SerializationGoal;
use khora_data::ecs::{Member, World};
use khora_data::scene::loading::LoadKind;

use super::super::authors::{authored, carry, edit_with, reloaded};
use super::super::rig::{placed, stand, zone_of_level, Journey};
use super::super::saved::{file_of, load, one_of, save, HOUSE};
use super::{
    assert_same, dormant_in, give, going_without, ids, missing, part, playing_in, stamps_of,
    try_load_without, without_the_mod, LANTERN, SWORD, WOOD,
};
use crate::stamped_project::{asset, bytes, edited, stamp_bytes, Engine};

/// **What the player accepted is accepted still once they go back to a checkpoint** laid before: it
/// is the same game.
#[test]
fn what_was_accepted_is_accepted_still_after_going_back() {
    let mut journey = playing_in(HOUSE);
    journey.arrive(WOOD);
    journey.leave(WOOD);
    let file = save(&mut journey, Some(HOUSE));
    let mut there = without_the_mod(&journey);
    load(&mut there, &file, Some(HOUSE));
    there.lay_a_checkpoint();
    there.engine.hub().go_without(&[asset(LANTERN)]);

    there.go_back();

    there.arrive(WOOD);
    assert_eq!(dormant_in(&there, Some(zone_of_level(WOOD))).len(), 1);
}

/// **A place whose opening is filed right after the load goes without what that load does**, as one
/// opened once it landed.
#[test]
fn a_place_filed_right_after_the_load_goes_without_the_same() {
    let mut journey = playing_in(HOUSE);
    let crate_ = journey.the("Crate");
    give(&mut journey, LANTERN, crate_);
    let file = save(&mut journey, Some(HOUSE));
    let mut there = without_the_mod(&journey);
    let house = bytes(&file_of(&there.levels, HOUSE));
    let kind = LoadKind::Game {
        save: bytes(&file),
        level: Some((asset(HOUSE), house)),
        levels: there.levels.clone(),
        without: vec![asset(LANTERN)],
    };

    let game = there.engine.file(kind);
    let wood = there.open(WOOD);
    there.settle();

    there.engine.assert_landed(game);
    there.engine.assert_landed(wood);
}

/// Returns another run of the game of `modded`, with the stamps of the mod at `back` alone.
fn with_only(modded: &Journey, back: &[&str]) -> Journey {
    let there = without_the_mod(modded);
    for path in back {
        there.project.write(path, &modded.project.read(path));
    }
    let engine = Engine::over(&there.project);
    Journey { engine, ..there }
}

/// Returns the strap of the imprint of root `root`, not one of an imprint hung from it.
fn strap_of(journey: &Journey, root: EntityId) -> EntityId {
    let world = &journey.engine.world;
    let mut straps = journey.called("Strap").into_iter();
    let own = |one: &EntityId| {
        let part = world.get::<Member>(*one);
        part.is_some_and(|part| part.root == root)
    };
    straps.find(own).expect("it has a strap")
}

/// **One stamp of the mod back and the other still gone**, in turn, each asked for alone: all is
/// there once both are.
#[test]
fn stamps_that_come_back_one_by_one_are_whole_in_the_end() {
    let mut journey = playing_in(HOUSE);
    journey.arrive(WOOD);
    let crate_ = journey.the("Crate");
    let lamp = journey.the("Lantern");
    let sword = give(&mut journey, SWORD, crate_);
    let lantern = give(&mut journey, LANTERN, sword);
    let hilt = give(&mut journey, SWORD, lamp);
    for (one, x) in [(sword, 21.0), (lantern, 22.0), (lamp, 23.0), (hilt, 24.0)] {
        journey.walk(one, x);
        let strap = strap_of(&journey, one);
        journey.walk(strap, x + 0.5);
    }
    let first = save(&mut journey, Some(HOUSE));
    let mut file = first.clone();
    let turns: [(&[&str], &[&str]); 5] = [
        (&[LANTERN], &[SWORD]),
        (&[], &[LANTERN, SWORD]),
        (&[SWORD], &[LANTERN]),
        (&[], &[LANTERN, SWORD]),
        (&[LANTERN], &[SWORD]),
    ];
    for (back, gone) in turns {
        let mut there = with_only(&journey, back);
        assert_eq!(missing(&mut there, &file, HOUSE, &[]), ids(gone));
        let read = try_load_without(&mut there, &file, HOUSE, &ids(gone));
        read.unwrap_or_else(|error| panic!("without {gone:?}: {error}"));
        file = save(&mut there, Some(HOUSE));
    }

    let (mut whole, _) = reloaded(&journey, &file, Some(HOUSE));

    let (mut all_along, _) = reloaded(&journey, &first, Some(HOUSE));
    assert_same(&mut whole, &mut all_along, "both are back");
}

/// Has the author of the wood `edit` it.
fn edit_the_wood(journey: &Journey, edit: impl FnOnce(&mut World)) {
    let stamps = stamps_of(journey, &[LANTERN]);
    let by = (stamps, SerializationGoal::EditorInterchange);
    edit_with(&journey.levels, WOOD, by, edit);
}

/// **What authors change while the mod is gone is told once it is back** as if it had never been: a
/// bearer taken off the level, a lantern moved, and a version of the stamps without a part edited.
#[test]
fn what_authors_change_meanwhile_comes_with_the_mod() {
    type Edit = fn(&Journey);
    let cases: [(&str, Edit); 3] = [
        ("the bearer is gone", |journey| {
            edit_the_wood(journey, |world| {
                let bearer = authored(world, 3);
                assert!(world.despawn(bearer));
            });
        }),
        ("the lantern is moved", |journey| {
            edit_the_wood(journey, |world| {
                for (n, x) in [(1, 100.0), (20, 200.0)] {
                    let one = world.entity_with_id(PersistentId::authored(n));
                    assert!(world.set_component(one.expect("of the wood"), placed(x)));
                }
            });
        }),
        ("the stamps have no gem", |journey| {
            for path in [LANTERN, SWORD] {
                let stamp = &stamps_of(journey, &[path]).0[&asset(path)];
                let stamp = edited(stamp, |world| {
                    let [gem, strap] = [3, 4].map(|n| authored(world, n));
                    assert!(world.despawn(gem));
                    assert!(world.set_component(strap, placed(500.0)));
                });
                journey.project.write(path, &stamp_bytes(&stamp));
            }
        }),
    ];
    for (case, edit) in cases {
        for is_taken_along in [false, true] {
            let context = format!("{case}, taken along: {is_taken_along}");
            let mut journey = playing_in(HOUSE);
            journey.arrive(WOOD);
            let [bearer, tree] =
                ["Tree 3", "Tree 1"].map(|name| one_of(&journey, Some(zone_of_level(WOOD)), name));
            let (lantern, bag) = (journey.the("Lantern"), journey.the("Bag"));
            let gem = part(&journey, lantern, "Gem");
            journey.walk(gem, 71.0);
            if is_taken_along {
                carry(&mut journey, tree, None);
                carry(&mut journey, lantern, None);
            } else {
                assert!(journey.world().set_parent(lantern, Some(bearer)));
            }
            let sword = give(&mut journey, SWORD, bag);
            let gem = part(&journey, sword, "Gem");
            let charm = stand(journey.world(), "Charm", 3.5);
            assert!(journey.world().set_parent(charm, Some(gem)));
            let file = save(&mut journey, Some(HOUSE));
            edit(&journey);

            let (mut there, _) = going_without(&journey, &file, HOUSE);

            let since = save(&mut there, Some(HOUSE));
            let (mut back, told) = reloaded(&journey, &since, Some(HOUSE));
            let (mut all_along, expected) = reloaded(&journey, &file, Some(HOUSE));
            assert_same(&mut back, &mut all_along, &context);
            assert_eq!(told, expected, "{context}");
        }
    }
}

/// **Back to a checkpoint laid without the mod, a place opened whole since lacks it again**, and is
/// saved right though its stamp can be read.
#[test]
fn back_to_a_place_that_lacked_a_lantern_its_save_is_right() {
    let mut journey = playing_in(HOUSE);
    journey.arrive(WOOD);
    let lantern = journey.the("Lantern");
    journey.walk(lantern, 30.0);
    let file = save(&mut journey, Some(HOUSE));
    let mut there = without_the_mod(&journey);
    // Damaged until then: the project knows the file.
    there.project.write(LANTERN, b"a shopping list");
    there.engine = Engine::over(&there.project);
    let read = try_load_without(&mut there, &file, HOUSE, &[asset(LANTERN)]);
    read.unwrap_or_else(|error| panic!("it loads without: {error}"));
    there.lay_a_checkpoint();
    there.leave(WOOD);
    there.project.write(LANTERN, &journey.project.read(LANTERN));
    there.engine.announce(LANTERN);
    there.settle();
    there.arrive(WOOD);
    assert_eq!(there.x(there.the("Lantern")), 30.0);

    there.go_back();

    assert!(there.called("Lantern").is_empty());
    let since = save(&mut there, Some(HOUSE));
    let (mut back, _) = reloaded(&journey, &since, Some(HOUSE));
    let (mut all_along, _) = reloaded(&journey, &file, Some(HOUSE));
    assert_same(&mut back, &mut all_along, "gone back");
}
