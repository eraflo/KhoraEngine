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

//! The player goes from level to level, and each level may hold one of its own.

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_data::ecs::{Children, Imprint, Member, World};
use khora_data::scene::{lay_stamp, SceneRecord};

use super::rig::{make_traveller, put, stand, Journey};
use crate::stamp_scenes::Turret;
use crate::stamped_project::{asset, edited, stamp_bytes, StampedProject};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";
const PLAYER: &str = "stamps/player.kstamp";

/// Puts the player, 10, in a level, with a bag, 11, beneath it.
fn put_player(world: &mut World) {
    let player = put(world, 10, "Player", 5.0);
    let bag = put(world, 11, "Bag", 0.5);
    make_traveller(world, player, "player");
    assert!(world.set_parent(bag, Some(player)));
}

/// Two levels of trees, each with a player of its own.
fn with_players() -> Journey {
    let journey = Journey::with_woods(&[WOOD, TOWN]);
    for path in [WOOD, TOWN] {
        journey.levels.edit(path, put_player);
    }
    journey
}

fn children_of(world: &World, entity: EntityId) -> Vec<EntityId> {
    let children = world.get::<Children>(entity);
    children.map_or_else(Vec::new, |children| children.0.clone())
}

/// **The player and its bag go along, living**: the same entities, wherever they are.
#[test]
fn the_player_and_the_bag_travel() {
    let mut journey = with_players();
    journey.arrive(WOOD);
    let [player, bag] = ["Player", "Bag"].map(|name| journey.the(name));
    let zones = [player, bag].map(|one| journey.engine.world.zone_of(one));
    assert_eq!(zones, [None; 2], "they are the game's");
    journey.walk(player, 40.0);
    let letter = stand(journey.world(), "Letter", 0.0);
    assert!(journey.world().set_parent(letter, Some(bag)));

    journey.leave(WOOD);

    assert_eq!(journey.engine.world.entity_count(), 3, "and nobody else");
    journey.arrive(TOWN);
    let party = ["Player", "Bag", "Letter"].map(|name| journey.the(name));
    assert_eq!(party, [player, bag, letter]);
    assert_eq!(journey.x(player), 40.0);
    let world = &journey.engine.world;
    assert_eq!(children_of(world, player), [bag]);
    assert_eq!(children_of(world, bag), [letter]);
    assert_eq!(party.map(|one| world.zone_of(one)), [None; 3]);
    let known = PersistentId::named("traveller:player");
    assert_eq!(world.persistent_id(player), Some(known));
}

/// **A zone come back to brings no second player**, whole or from its sheet.
#[test]
fn a_zone_reopened_makes_no_second_player() {
    for sheets_wait in [false, true] {
        let mut journey = with_players();
        journey.sheets_wait = sheets_wait;
        journey.arrive(WOOD);
        let player = journey.the("Player");
        journey.leave(WOOD);

        journey.arrive(WOOD);

        assert_eq!(journey.the("Player"), player);
        journey.the("Bag");
        assert_eq!(journey.engine.world.entity_count(), 5);
    }
}

/// **Each level may hold its player**, to be played alone: the game keeps the first it met.
#[test]
fn each_level_may_hold_its_player() {
    let mut journey = with_players();
    journey.arrive(WOOD);
    let player = journey.the("Player");

    journey.arrive(TOWN);

    assert_eq!(journey.the("Player"), player);
    journey.the("Bag");
    let mut alone = with_players();
    alone.arrive(TOWN);
    alone.the("Player");
}

/// **Two levels opened at once bring one player**, that of the first.
#[test]
fn two_levels_opened_at_once_bring_one_player() {
    let mut journey = with_players();
    let tickets = [WOOD, TOWN].map(|path| journey.open(path));

    journey.settle();

    for ticket in tickets {
        journey.engine.assert_landed(ticket);
    }
    journey.the("Player");
    journey.the("Bag");
    assert_eq!(journey.engine.world.entity_count(), 8);
}

/// **A player who died is not brought back** by a level, the same or another.
#[test]
fn a_dead_player_is_not_brought_again() {
    let mut journey = with_players();
    journey.arrive(WOOD);
    let player = journey.the("Player");
    assert_eq!(journey.world().despawn_subtree(player), 2);

    journey.arrive(TOWN);
    assert!(journey.called("Player").is_empty());
    journey.leave(WOOD);
    journey.arrive(WOOD);

    assert!(journey.called("Player").is_empty());
    assert!(journey.called("Bag").is_empty());
}

/// **A player the game made itself is the one a level would bring**, by its name.
#[test]
fn a_player_made_in_play_is_the_levels_own() {
    let mut journey = with_players();
    let own = stand(journey.world(), "Own", 1.0);
    make_traveller(journey.world(), own, "player");

    journey.arrive(WOOD);

    assert!(journey.called("Player").is_empty());
    assert!(journey.called("Bag").is_empty());
    assert_eq!(journey.the("Own"), own);
    journey.leave(WOOD);
    assert_eq!(journey.engine.world.entity_count(), 1, "it stays");
}

/// **A player made in play and dead since is not brought by a level opened later.**
#[test]
fn a_player_made_in_play_and_dead_is_not_brought() {
    let mut journey = with_players();
    journey.arrive(TOWN);
    let player = journey.the("Player");
    assert_eq!(journey.world().despawn_subtree(player), 2);
    let horse = stand(journey.world(), "Horse", 1.0);
    make_traveller(journey.world(), horse, "horse");
    journey.leave(TOWN);
    assert_eq!(journey.the("Horse"), horse, "it travels, made in a zone");
    assert!(journey.world().despawn(horse));
    journey.levels.edit(WOOD, |world| {
        let horse = put(world, 12, "Horse", 6.0);
        make_traveller(world, horse, "horse");
    });

    journey.arrive(WOOD);

    assert!(journey.called("Horse").is_empty());
}

/// The player's stamp: a body, told apart by its name, and a hand.
fn player_stamp() -> (SceneRecord, Turret) {
    let form = crate::stamp_scenes::turret();
    let record = edited(&form.record, |world| {
        let body = world.entity_with_id(form.root).expect("the root");
        make_traveller(world, body, "player");
    });
    (record, form)
}

/// **A player laid from a stamp travels**, its parts known within the player.
#[test]
fn a_player_stamped_travels() {
    let project = StampedProject::new();
    let (record, form) = player_stamp();
    project.write(PLAYER, &stamp_bytes(&record));
    let mut journey = Journey::over(project);
    for path in [WOOD, TOWN] {
        let stamps = journey.stamps(PLAYER);
        journey.levels.author_with(path, stamps.clone(), |world| {
            put(world, 1, "Tree", 1.0);
            lay_stamp(world, asset(PLAYER), &*stamps).expect("the player is laid");
        });
    }

    journey.arrive(WOOD);

    let known = PersistentId::named("traveller:player");
    let parts = [form.barrel, form.sight].map(|part| PersistentId::within(known, part));
    let player = journey.engine.live(known).expect("the player is there");
    let parts = parts.map(|part| journey.engine.live(part).expect("known within it"));
    journey.leave(WOOD);
    journey.arrive(TOWN);
    assert_eq!(journey.the("Turret"), player);
    assert_eq!(["Barrel", "Sight"].map(|name| journey.the(name)), parts);
    let world = &journey.engine.world;
    let stamp = asset(PLAYER);
    assert_eq!(world.get::<Imprint>(player), Some(&Imprint { stamp }));
    for part in parts {
        assert_eq!(world.zone_of(part), None);
        let member = world.get::<Member>(part).expect("a member still");
        assert_eq!(member.root, player);
    }
}
