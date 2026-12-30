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

//! What names an entity of a place left, and what a place left names, through a game's
//! frames: a key and its door, a guard and the player.

use khora_core::ecs::entity::EntityId;
use khora_core::script::ScriptValue;
use khora_data::ecs::{
    ComponentKey, ComponentProvenance, FieldKind, PackedField, PackedLayout, RuntimeComponentDecl,
    SemanticDomain, World,
};
use khora_data::scene::record::ReportKind;

use super::rig::{make_traveller, put, stand, zone_of_level, Journey};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// Returns the key of `Aim`, whose one field names an entity, declared if it was not.
fn aim(world: &mut World) -> ComponentKey {
    if let Some(key) = world.components().key_named("Aim") {
        return key;
    }
    let nowhere = world.nowhere_entity().expect("reserved from the start");
    let at = PackedField {
        name: "at".to_owned(),
        kind: FieldKind::Entity,
        default: ScriptValue::Entity(nowhere),
    };
    let declared = world.register_runtime_component(RuntimeComponentDecl {
        name: "Aim".to_owned(),
        domain: SemanticDomain::Script,
        provenance: ComponentProvenance::Authored,
        resumable: false,
        layout: PackedLayout::new(vec![at]).expect("a valid layout"),
    });
    declared.expect("`Aim` registers")
}

/// Makes `holder`, that aims at no one yet, aim at `whom`.
#[track_caller]
pub(super) fn aim_at(world: &mut World, holder: EntityId, whom: EntityId) {
    let key = aim(world);
    let aimed = ScriptValue::Struct(vec![("at".to_owned(), ScriptValue::Entity(whom))]);
    let given = world.add_runtime_component(holder, key, &aimed);
    given.expect("it aims at no one yet");
}

/// Returns whom `holder` aims at, whatever became of them.
#[track_caller]
pub(super) fn aimed_at(world: &World, holder: EntityId) -> EntityId {
    let key = world.components().key_named("Aim").expect("declared");
    let held = world.row(holder, key).and_then(|row| row.field(0));
    match held {
        Some(ScriptValue::Entity(whom)) => whom,
        held => panic!("{holder:?} aims at {held:?}"),
    }
}

/// A game whose key, "Key", names the wood's first tree, left; and those two.
fn with_a_key(sheets_wait: bool) -> (Journey, [EntityId; 2]) {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    journey.sheets_wait = sheets_wait;
    let key = stand(journey.world(), "Key", 0.0);
    journey.arrive(WOOD);
    let door = journey.the("Tree 1");
    aim_at(journey.world(), key, door);
    journey.leave(WOOD);
    (journey, [key, door])
}

/// **A key opens its door again**, each time the game comes back, whether the place was
/// written meanwhile or not.
#[test]
fn a_key_opens_its_door_again() {
    for sheets_wait in [false, true] {
        let (mut journey, [key, door]) = with_a_key(sheets_wait);
        for round in 0..3 {
            let context = format!("sheets wait: {sheets_wait}, round {round}");
            assert!(!journey.world().contains(door), "{context}");
            assert!(journey.world().is_asleep(door), "{context}");
            journey.arrive(TOWN);
            for _ in 0..20 {
                stand(journey.world(), "Coin", 0.0);
            }

            journey.arrive(WOOD);

            let tree = journey.the_one_of(zone_of_level(WOOD), "Tree 1");
            assert_eq!(tree, door, "{context}");
            assert_eq!(aimed_at(&journey.engine.world, key), door, "{context}");
            assert!(!journey.world().is_asleep(door), "{context}");
            for path in [WOOD, TOWN] {
                journey.leave(path);
            }
        }
    }
}

/// **A guard finds the player again**, who went along, and one the game made.
#[test]
fn a_guard_finds_the_player_again() {
    for sheets_wait in [false, true] {
        let mut journey = Journey::with_woods(&[WOOD, TOWN]);
        journey.sheets_wait = sheets_wait;
        journey.levels.edit(WOOD, |world| {
            let player = put(world, 9, "Player", 5.0);
            make_traveller(world, player, "player");
        });
        let stone = stand(journey.world(), "Stone", 0.0);
        journey.arrive(WOOD);
        let player = journey.the("Player");
        let guards = ["Tree 1", "Tree 2"].map(|name| journey.the(name));
        for (guard, whom) in guards.into_iter().zip([player, stone]) {
            aim_at(journey.world(), guard, whom);
        }

        journey.leave(WOOD);
        journey.arrive(TOWN);
        journey.leave(TOWN);
        journey.arrive(WOOD);

        assert_eq!(["Tree 1", "Tree 2"].map(|name| journey.the(name)), guards);
        let aimed = guards.map(|guard| aimed_at(&journey.engine.world, guard));
        assert_eq!(aimed, [player, stone], "sheets wait: {sheets_wait}");
        assert!(journey.world().contains(player));
    }
}

/// **Each level's own guard aims at the game's one player**, whichever level brought it.
#[test]
fn a_levels_reference_to_its_player_binds() {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    for path in [WOOD, TOWN] {
        journey.levels.edit(path, |world| {
            let player = put(world, 9, "Player", 5.0);
            make_traveller(world, player, "player");
            let guard = put(world, 8, "Guard", 6.0);
            aim_at(world, guard, player);
        });
    }
    journey.arrive(WOOD);
    let player = journey.the("Player");
    journey.leave(WOOD);
    for path in [TOWN, WOOD, TOWN] {
        journey.arrive(path);

        let guard = journey.the("Guard");
        assert_eq!(aimed_at(&journey.engine.world, guard), player, "{path}");
        assert_eq!(journey.the("Player"), player, "{path}");
        journey.leave(path);
    }
}

/// A game that left the wood and the town, the first tree of each aiming at the other's; and
/// those trees.
fn left_facing_each_other(sheets_wait: bool) -> (Journey, [EntityId; 2]) {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    journey.sheets_wait = sheets_wait;
    let trees = [WOOD, TOWN].map(|path| {
        journey.arrive(path);
        journey.the_one_of(zone_of_level(path), "Tree 1")
    });
    aim_at(journey.world(), trees[0], trees[1]);
    aim_at(journey.world(), trees[1], trees[0]);
    for path in [WOOD, TOWN] {
        journey.leave(path);
    }
    (journey, trees)
}

/// Fails unless the first tree of each level is one of `trees`, aiming at the other.
#[track_caller]
fn assert_facing_each_other(journey: &Journey, trees: [EntityId; 2], context: &str) {
    let there = [WOOD, TOWN].map(|path| journey.the_one_of(zone_of_level(path), "Tree 1"));
    assert_eq!(there, trees, "{context}");
    let aimed = trees.map(|tree| aimed_at(&journey.engine.world, tree));
    assert_eq!(aimed, [trees[1], trees[0]], "{context}");
}

/// **Two places left aim at each other still**, whichever is come back to first.
#[test]
fn a_reference_between_two_closed_zones() {
    for sheets_wait in [false, true] {
        for order in [[WOOD, TOWN], [TOWN, WOOD]] {
            let (mut journey, trees) = left_facing_each_other(sheets_wait);
            for path in order {
                journey.arrive(path);
            }
            let context = format!("{order:?}, sheets wait: {sheets_wait}");
            assert_facing_each_other(&journey, trees, &context);
        }
    }
}

/// **A place opened while one that names it loads is named right**: both filed together, or
/// the second once the first was read.
#[test]
fn a_zone_opened_while_another_that_names_it_loads() {
    for frames_between in [0, 1] {
        let (mut journey, trees) = left_facing_each_other(false);
        let first = journey.open(WOOD);
        for _ in 0..frames_between {
            journey.frame();
        }
        let second = journey.open(TOWN);
        journey.settle();

        for ticket in [first, second] {
            journey.engine.assert_landed(ticket);
        }
        assert_facing_each_other(&journey, trees, &format!("{frames_between} frames"));
    }
}

/// A game in the wood that left the town, whose first tree aims at the wood's; and the town's
/// tree, then the wood's.
fn with_a_key_left_in_town() -> (Journey, [EntityId; 2]) {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    for path in [WOOD, TOWN] {
        journey.arrive(path);
    }
    let [door, key] = [WOOD, TOWN].map(|path| journey.the_one_of(zone_of_level(path), "Tree 1"));
    aim_at(journey.world(), key, door);
    journey.leave(TOWN);
    (journey, [key, door])
}

/// **A door whose place is left while its key loads is named asleep**, and opens once back.
#[test]
fn a_door_closed_while_its_key_is_loading() {
    let (mut journey, [key, door]) = with_a_key_left_in_town();
    let ticket = journey.open(TOWN);
    journey.frame();
    assert!(!journey.world().contains(key), "it is not landed yet");
    assert!(journey.close(zone_of_level(WOOD)));
    journey.settle();

    journey.engine.assert_landed(ticket);
    assert_eq!(journey.the("Tree 1"), key);
    assert_eq!(aimed_at(&journey.engine.world, key), door);
    assert!(journey.world().is_asleep(door));

    journey.arrive(WOOD);
    assert_eq!(journey.the_one_of(zone_of_level(WOOD), "Tree 1"), door);
}

/// **A door destroyed while its key loads is named by no one**, as the load says.
#[test]
fn a_door_destroyed_while_its_key_is_loading() {
    let (mut journey, [key, door]) = with_a_key_left_in_town();
    let ticket = journey.open(TOWN);
    journey.frame();
    assert!(!journey.world().contains(key), "it is not landed yet");
    assert!(journey.world().despawn(door));
    journey.settle();

    let outcome = journey.engine.hub().take_outcome(ticket);
    let report = outcome.expect("it landed").expect("it reads");
    let is_told = |kind| report.entries.iter().any(|entry| entry.kind == kind);
    assert!(is_told(ReportKind::DeadReference), "{:?}", report.entries);
    assert_eq!(journey.the("Tree 1"), key);
    for _ in 0..50 {
        stand(journey.world(), "Coin", 0.0);
    }
    let aimed = aimed_at(&journey.engine.world, key);
    let world = journey.world();
    assert!(!world.contains(aimed) && !world.is_asleep(aimed));
}

/// **An opening the world went back during names whom it did then**: its door destroyed since
/// is there again.
#[test]
fn an_opening_gone_back_to_names_whom_it_did_then() {
    let (mut journey, [key, door]) = with_a_key_left_in_town();
    journey.open(TOWN);
    journey.lay_a_checkpoint();
    assert!(journey.world().despawn(door));
    journey.settle();
    let aimed = aimed_at(&journey.engine.world, key);
    assert!(!journey.world().contains(aimed), "it is dead");

    journey.go_back();

    let there = journey.the_one_of(zone_of_level(TOWN), "Tree 1");
    assert_eq!(there, key);
    assert_eq!(aimed_at(&journey.engine.world, key), door);
    assert!(journey.world().contains(door));
}

/// **Going back puts sleepers back to sleep**: a door opened, then broken, sleeps again and is
/// found by its key.
#[test]
fn going_back_puts_sleepers_back_to_sleep() {
    for sheets_wait in [false, true] {
        let (mut journey, [key, door]) = with_a_key(sheets_wait);
        journey.lay_a_checkpoint();
        for round in 0..2 {
            let context = format!("sheets wait: {sheets_wait}, round {round}");
            journey.arrive(WOOD);
            assert_eq!(journey.the("Tree 1"), door, "{context}");
            assert!(journey.world().despawn(door));

            journey.go_back();

            assert!(journey.world().is_asleep(door), "{context}");
            assert_eq!(aimed_at(&journey.engine.world, key), door, "{context}");
        }
        journey.arrive(WOOD);
        assert_eq!(journey.the("Tree 1"), door);
    }
}
