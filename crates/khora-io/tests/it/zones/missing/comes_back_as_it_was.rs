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

//! What slept for lack of a mod is, once it is back, as the game that had it all along has it: the
//! order of the children, who followed whom, and who is named.

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_core::scene::SceneFile;
use khora_data::ecs::{Light, Name, World};
use khora_data::scene::{lay_stamp, read_save_file, SheetKey};
use khora_io::zones::ZoneStage;

use super::super::authors::{above, authored, beneath, carry, live, reloaded};
use super::super::references::{aim_at, aimed_at};
use super::super::rig::{make_traveller, stand, zone_of_level, Journey};
use super::super::saved::{one_of, parts, save, trees_and_a_lamp, HOUSE};
use super::{
    both, give, going_without, identify, part, playing_in, reverse_children, stamps_of, start,
    with_the_mod, DUNGEON, LANTERN, SWORD, TOWN, WOOD,
};
use crate::stamped_project::asset;

const SWORD_MADE: u64 = 1;
const CHARM_MADE: u64 = 2;

/// Returns the identity of the `n`th thing a test makes, the same each run.
fn made(n: u64) -> PersistentId {
    PersistentId::seeded(11, n)
}

/// Gives a sword of the mod to `bearer`, known as the same each run.
fn give_a_sword(journey: &mut Journey, bearer: EntityId) -> EntityId {
    let sword = give(journey, SWORD, bearer);
    identify(journey.world(), sword, made(SWORD_MADE));
    sword
}

/// Hangs a charm made in play from the stem of `sword`, in the place it is in.
fn hang_a_charm_from_the_stem(journey: &mut Journey, sword: EntityId) {
    let stem = part(journey, sword, "Stem");
    let zone = journey.engine.world.zone_of(sword);
    let world = journey.world();
    let active = world.active_zone();
    world.set_active_zone(zone);
    let charm = stand(world, "Charm", 7.0);
    world.set_active_zone(active);
    world.set_persistent_id(charm, made(CHARM_MADE));
    assert!(world.set_parent(charm, Some(stem)));
}

/// Returns the game of `there`, played without the mod, saved and loaded with it.
#[track_caller]
fn once_back(modded: &Journey, there: &mut Journey) -> Journey {
    let since = save(there, Some(HOUSE));
    reloaded(modded, &since, Some(HOUSE)).0
}

/// Returns the names of those that hang from `one`, in order.
fn children_of(journey: &Journey, one: EntityId) -> Vec<String> {
    let world = &journey.engine.world;
    let name = |one: EntityId| world.get::<Name>(one).expect("named").as_str().to_owned();
    beneath(journey, one).into_iter().map(name).collect()
}

/// Closes the zone of the level at `path`, if it is open in `game`.
fn leave_if_open(game: &mut Journey, path: &str) {
    if game.stage(zone_of_level(path)) == Some(ZoneStage::Open) {
        game.leave(path);
    }
}

/// Returns a game in the wood, whose first tree bears the second, a lantern of the mod and the
/// lamp, put by the player in the other order; and its save.
fn with_children_reversed() -> (Journey, SceneFile) {
    let journey = with_the_mod();
    let stamps = stamps_of(&journey, &[LANTERN]);
    journey
        .levels
        .author_with(WOOD, stamps.clone(), |world: &mut World| {
            trees_and_a_lamp(world);
            let lantern = lay_stamp(world, asset(LANTERN), &*stamps).expect("it is laid");
            identify(world, lantern, PersistentId::authored(20));
            let tree = authored(world, 1);
            for one in [authored(world, 2), lantern, authored(world, 4)] {
                assert!(world.set_parent(one, Some(tree)));
            }
        });
    let mut journey = start(journey, HOUSE);
    journey.arrive(WOOD);
    reverse_the_children(&mut journey);
    let file = save(&mut journey, Some(HOUSE));
    (journey, file)
}

/// Reverses the order of those that hang from the wood's first tree.
fn reverse_the_children(game: &mut Journey) {
    let tree = the_tree(game);
    reverse_children(game.world(), tree);
}

/// Returns the wood's first tree.
#[track_caller]
fn the_tree(game: &Journey) -> EntityId {
    one_of(game, Some(zone_of_level(WOOD)), "Tree 1")
}

/// **Children put back as the level has them while the mod was gone stay so**: the order the save
/// held before does not come back with the mod.
#[test]
fn an_order_undone_without_the_mod_stays_undone() {
    let (journey, file) = with_children_reversed();

    let [mut there, all_along] = both(&journey, &file, HOUSE, reverse_the_children);

    assert_eq!(children_of(&there, the_tree(&there)), ["Tree 2", "Lamp"]);
    let back = once_back(&journey, &mut there);
    let order = children_of(&all_along, the_tree(&all_along));
    assert_eq!(order, ["Tree 2", "Lantern", "Lamp"]);
    assert_eq!(children_of(&back, the_tree(&back)), order);
}

/// **A game saved and loaded again without the mod holds the same orders each time**, not one more
/// for each time.
#[test]
fn an_order_kept_is_written_once_however_often_the_game_is_saved() {
    let (journey, mut file) = with_children_reversed();
    let mut written = Vec::new();
    for _ in 0..4 {
        let (mut there, _) = going_without(&journey, &file, HOUSE);
        file = save(&mut there, Some(HOUSE));
        let save = parts(&file);
        let sheet = save.sheet(SheetKey::Zone(zone_of_level(WOOD)));
        let sheet = read_save_file(sheet.expect("the wood has one")).expect("it reads");
        written.push(sheet.sheet.orders.len());
    }

    assert!(written.iter().all(|n| *n == written[0]), "{written:?}");
}

/// **One of a level hung from a sword of the mod keeps its place among the sword's own**, nothing
/// done meanwhile.
#[test]
fn one_hung_from_a_missing_sword_keeps_its_place_among_its_parts() {
    let mut journey = playing_in(HOUSE);
    let [bearer, hung] = ["Tree 1", "Tree 2"].map(|name| one_of(&journey, None, name));
    let sword = give_a_sword(&mut journey, bearer);
    assert!(journey.world().set_parent(hung, Some(sword)));
    let order = children_of(&journey, sword);
    assert_eq!(order, ["Stem", "Strap", "Tree 2"]);
    let file = save(&mut journey, Some(HOUSE));

    let (mut there, _) = going_without(&journey, &file, HOUSE);

    let back = once_back(&journey, &mut there);
    assert_eq!(children_of(&back, live(&back, made(SWORD_MADE))), order);
}

/// **What hangs from a part of a missing sword goes where the sword goes**: its bearer taken to the
/// town, it is in the town too, not left in the house beneath one that is elsewhere.
#[test]
fn what_hangs_from_a_part_of_a_missing_sword_goes_with_it() {
    let mut journey = playing_in(HOUSE);
    let crate_ = journey.the("Crate");
    let sword = give_a_sword(&mut journey, crate_);
    hang_a_charm_from_the_stem(&mut journey, sword);
    journey.arrive(TOWN);
    let file = save(&mut journey, Some(HOUSE));

    let [mut there, all_along] = both(&journey, &file, HOUSE, |game| {
        let crate_ = game.the("Crate");
        carry(game, crate_, Some(zone_of_level(TOWN)));
    });

    let back = once_back(&journey, &mut there);
    let place = |game: &Journey| {
        let charm = live(game, made(CHARM_MADE));
        let world = &game.engine.world;
        let bearer = above(game, charm).and_then(|above| world.persistent_id(above));
        (world.zone_of(charm), bearer)
    };
    assert_eq!(place(&all_along).0, Some(zone_of_level(TOWN)));
    assert_eq!(place(&back), place(&all_along));
}

/// **Let off a level that is missing, the player keeps what hangs from a part of their sword**,
/// whose stamp is missing too.
#[test]
fn what_hangs_from_a_part_of_a_missing_sword_is_let_off_with_it() {
    let mut journey = playing_in(HOUSE);
    journey.arrive(DUNGEON);
    let player = journey.the("Player");
    carry(&mut journey, player, Some(zone_of_level(DUNGEON)));
    let sword = give_a_sword(&mut journey, player);
    hang_a_charm_from_the_stem(&mut journey, sword);
    let file = save(&mut journey, Some(HOUSE));

    let [mut there, all_along] = both(&journey, &file, HOUSE, |game| leave_if_open(game, DUNGEON));

    let back = once_back(&journey, &mut there);
    let bearer = |game: &Journey| {
        let charm = game.engine.live(made(CHARM_MADE));
        let above = charm.and_then(|charm| above(game, charm));
        above.and_then(|above| game.engine.world.persistent_id(above))
    };
    assert!(bearer(&all_along).is_some(), "it hangs from the stem");
    assert_eq!(bearer(&back), bearer(&all_along));
}

/// **A traveller whose stamp is missing is let off a place left**, as any traveller is: the game
/// is not without them once the mod is back.
#[test]
fn a_dormant_traveller_is_let_off_a_place_left() {
    let mut journey = playing_in(HOUSE);
    journey.arrive(TOWN);
    let tree = one_of(&journey, Some(zone_of_level(TOWN)), "Tree 1");
    let hero = give_a_sword(&mut journey, tree);
    make_traveller(journey.world(), hero, "hero");
    let file = save(&mut journey, Some(HOUSE));

    let [mut there, all_along] = both(&journey, &file, HOUSE, |game| game.leave(TOWN));

    let back = once_back(&journey, &mut there);
    let is_there = |game: &Journey| game.engine.live(made(SWORD_MADE)).is_some();
    assert!(is_there(&all_along), "they are let off with the mod");
    assert!(is_there(&back), "they stayed in the town left");
}

/// Returns whether the first tree of the house aims at someone, there or asleep.
#[track_caller]
fn is_aiming(game: &Journey) -> bool {
    let world = &game.engine.world;
    let whom = aimed_at(world, one_of(game, None, "Tree 1"));
    world.contains(whom) || world.is_asleep(whom)
}

/// **A name to a part of a missing sword that was destroyed names no one** once the mod is back: it
/// does not wait for ever.
#[test]
fn a_name_to_a_part_of_a_missing_sword_destroyed_names_no_one() {
    let mut journey = playing_in(HOUSE);
    let crate_ = journey.the("Crate");
    let sword = give_a_sword(&mut journey, crate_);
    let gem = part(&journey, sword, "Gem");
    let holder = one_of(&journey, None, "Tree 1");
    aim_at(journey.world(), holder, gem);
    let file = save(&mut journey, Some(HOUSE));

    let [mut there, all_along] = both(&journey, &file, HOUSE, |game| {
        let crate_ = game.the("Crate");
        assert!(game.world().despawn_subtree(crate_) > 0);
    });

    let mut back = once_back(&journey, &mut there);
    assert!(!is_aiming(&all_along), "the gem is gone");
    assert!(!is_aiming(&back), "it waits for a gem that is gone");
    assert_eq!(parts(&save(&mut back, Some(HOUSE))).waiting, []);
}

/// **A name to one taken from the house to a level that is missing is kept**, and finds them once
/// that level opens again.
#[test]
fn a_name_to_one_taken_to_a_missing_level_is_kept() {
    let mut journey = playing_in(HOUSE);
    journey.arrive(DUNGEON);
    let [holder, lamp] = ["Tree 1", "Lamp"].map(|name| one_of(&journey, None, name));
    aim_at(journey.world(), holder, lamp);
    carry(&mut journey, lamp, Some(zone_of_level(DUNGEON)));
    let file = save(&mut journey, Some(HOUSE));

    let [mut there, all_along] = both(&journey, &file, HOUSE, |game| leave_if_open(game, DUNGEON));

    let back = once_back(&journey, &mut there);
    let whom = |mut game: Journey| {
        game.arrive(DUNGEON);
        let world = &game.engine.world;
        world.persistent_id(aimed_at(world, one_of(&game, None, "Tree 1")))
    };
    let lamp = Some(PersistentId::authored(4));
    assert_eq!(whom(all_along), lamp);
    assert_eq!(whom(back), lamp);
}

/// **One of a level given a light in play is saved once beneath a missing sword**: the save made
/// without the mod loads, and they hang there, lit.
#[test]
fn one_of_a_level_lit_in_play_is_saved_once_beneath_a_missing_sword() {
    let mut journey = playing_in(HOUSE);
    let crate_ = journey.the("Crate");
    let sword = give_a_sword(&mut journey, crate_);
    let tree = one_of(&journey, None, "Tree 1");
    let world = journey.world();
    world.add_component(tree, Light::point()).expect("unlit");
    assert!(world.set_parent(tree, Some(sword)));
    let file = save(&mut journey, Some(HOUSE));
    let (mut there, _) = going_without(&journey, &file, HOUSE);

    let back = once_back(&journey, &mut there);

    let tree = one_of(&back, None, "Tree 1");
    assert_eq!(above(&back, tree), Some(live(&back, made(SWORD_MADE))));
    assert!(back.engine.world.get::<Light>(tree).is_some());
}

/// **One hung from the missing lantern of a place and gone from that place hangs from it no more**:
/// taken to the house, or a traveller let off as the place is left.
#[test]
fn one_gone_from_the_place_of_a_missing_lantern_hangs_from_it_no_more() {
    type Go = fn(&mut Journey);
    let cases: [(&str, Go); 2] = [
        ("taken to the house", |game| {
            let one = live(game, made(CHARM_MADE));
            carry(game, one, None);
        }),
        ("let off the wood", |game| {
            game.leave(WOOD);
            game.arrive(WOOD);
        }),
    ];
    for (case, go) in cases {
        let mut journey = playing_in(HOUSE);
        journey.arrive(WOOD);
        let (crate_, lantern) = (journey.the("Crate"), journey.the("Lantern"));
        let world = journey.world();
        world.set_persistent_id(crate_, made(CHARM_MADE));
        make_traveller(world, crate_, "crate");
        assert!(world.set_parent(crate_, Some(lantern)));
        let file = save(&mut journey, Some(HOUSE));

        let [mut there, all_along] = both(&journey, &file, HOUSE, go);

        let back = once_back(&journey, &mut there);
        for (game, which) in [(&all_along, "with the mod all along"), (&back, "once back")] {
            let one = live(game, made(CHARM_MADE));
            assert_eq!(game.engine.world.zone_of(one), None, "{case}, {which}");
            assert_eq!(above(game, one), None, "{case}, {which}");
        }
    }
}
