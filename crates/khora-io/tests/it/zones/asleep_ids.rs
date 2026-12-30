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

//! The ids of the places left: given to no one while something may name them, and given back
//! once too many sleep that nothing names.

use std::collections::HashSet;

use khora_core::ecs::entity::EntityId;
use khora_core::script::ScriptValue;
use khora_data::ecs::{
    ComponentProvenance, FieldKind, PackedField, PackedLayout, RuntimeComponentDecl,
    SemanticDomain, World,
};
use khora_data::scene::loading::LoadKind;

use super::references::{aim_at, aimed_at};
use super::replaced::saved_game;
use super::rig::{stand, zone_of_level, Journey};
use crate::checkpoints_over_scene_loads::scene_of;

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// Entities enough, asleep, for the ids no one names to be looked for: past 4,096.
const CROWD: usize = 4_500;

/// Spawns `many` entities that hold nothing, in the active zone.
fn crowd(world: &mut World, many: usize) -> Vec<EntityId> {
    (0..many).map(|_| world.spawn(())).collect()
}

/// Returns how many of `entities` sleep.
fn asleep(journey: &Journey, entities: &[EntityId]) -> usize {
    let sleeping = |entity: &&EntityId| journey.engine.world.is_asleep(**entity);
    entities.iter().filter(sleeping).count()
}

/// Enters the wood, active, and makes `many` entities there; returns them.
fn a_crowd_in_the_wood(journey: &mut Journey, many: usize) -> Vec<EntityId> {
    journey.arrive(WOOD);
    let wood = Some(zone_of_level(WOOD));
    assert_eq!(journey.engine.world.active_zone(), wood);
    crowd(journey.world(), many)
}

/// Fails if one alive has the index of one of `kept`.
#[track_caller]
fn assert_given_to_no_one(journey: &Journey, kept: &[EntityId], context: &str) {
    let kept: HashSet<u32> = kept.iter().map(|one| one.index).collect();
    let mut there = journey.engine.world.iter_entities();
    let taken = there.find(|one| kept.contains(&one.index));
    assert_eq!(taken, None, "{context}");
}

/// **An id asleep is given to no one**: neither to what is spawned, nor to a scene added, frame
/// after frame.
#[test]
fn an_id_asleep_is_given_to_no_one() {
    for sheets_wait in [false, true] {
        let context = format!("sheets wait: {sheets_wait}");
        let mut journey = Journey::with_woods(&[WOOD, TOWN]);
        journey.sheets_wait = sheets_wait;
        journey.arrive(WOOD);
        let trees = ["Tree 1", "Tree 2", "Tree 3"].map(|name| journey.the(name));
        journey.leave(WOOD);
        for _ in 0..4 {
            crowd(journey.world(), 20);
            let ticket = journey.engine.file(LoadKind::Add(scene_of("Added")));
            journey.settle();
            journey.engine.assert_landed(ticket);
            assert_given_to_no_one(&journey, &trees, &context);
        }
        journey.arrive(TOWN);
        assert_given_to_no_one(&journey, &trees, &context);
        assert_eq!(asleep(&journey, &trees), 3, "{context}");

        journey.arrive(WOOD);

        let again = ["Tree 1", "Tree 2", "Tree 3"]
            .map(|name| journey.the_one_of(zone_of_level(WOOD), name));
        assert_eq!(again, trees, "{context}");
    }
}

/// Fails unless `sleepers` are dead, and their indices given to others.
#[track_caller]
fn assert_serve_again(journey: &mut Journey, sleepers: &[EntityId], context: &str) {
    for one in sleepers {
        let world = journey.world();
        assert!(!world.is_asleep(*one) && !world.contains(*one), "{context}");
    }
    let made: HashSet<EntityId> = crowd(journey.world(), 200).into_iter().collect();
    for one in sleepers {
        let serves = made.iter().any(|new| new.index == one.index);
        assert!(serves, "{context}: the index of {one:?} serves again");
        assert!(!made.contains(one), "{context}: {one:?} is given again");
    }
}

/// **Another scene or game in the world's place forgets the sleepers**: no zone they could come
/// back with is left.
#[test]
fn a_level_replaced_forgets_the_sleepers() {
    for sheets_wait in [false, true] {
        for other in [LoadKind::Replace(scene_of("New")), saved_game()] {
            let context = format!("{other:?}, sheets wait: {sheets_wait}");
            let mut journey = Journey::with_woods(&[WOOD]);
            journey.sheets_wait = sheets_wait;
            journey.arrive(WOOD);
            let trees = ["Tree 1", "Tree 2", "Tree 3"].map(|name| journey.the(name));
            journey.leave(WOOD);
            assert_eq!(asleep(&journey, &trees), 3, "{context}");

            let ticket = journey.engine.file(other);
            journey.settle();
            journey.engine.assert_landed(ticket);

            assert_serve_again(&mut journey, &trees, &context);
        }
    }
}

/// **So does a world told to forget its zones.**
#[test]
fn zones_all_forgotten_forget_their_sleepers() {
    for sheets_wait in [false, true] {
        let mut journey = Journey::with_woods(&[WOOD]);
        journey.sheets_wait = sheets_wait;
        journey.arrive(WOOD);
        let trees = ["Tree 1", "Tree 2", "Tree 3"].map(|name| journey.the(name));
        journey.leave(WOOD);
        assert_eq!(asleep(&journey, &trees), 3);

        let hub = journey.engine.hub();
        hub.zones().forget_all(journey.world());

        let context = format!("sheets wait: {sheets_wait}");
        assert_serve_again(&mut journey, &trees, &context);
    }
}

/// **Past the bound, the ids no one names are given back**, and the one a key names is kept:
/// the place is found whole, that door under its id.
#[test]
fn an_id_named_by_no_one_is_given_back() {
    let mut journey = Journey::with_woods(&[WOOD]);
    let key = stand(journey.world(), "Key", 0.0);
    let there = a_crowd_in_the_wood(&mut journey, CROWD);
    let door = there[CROWD / 2];
    aim_at(journey.world(), key, door);

    journey.leave(WOOD);
    journey.settle();

    assert_eq!(asleep(&journey, &there), 1, "the door alone");
    assert!(journey.world().is_asleep(door));
    assert_eq!(journey.sweeps_run, 1);
    journey.arrive(WOOD);
    assert_eq!(journey.engine.world.entity_count(), CROWD + 4);
    assert!(journey.world().contains(door));
    assert_eq!(aimed_at(&journey.engine.world, key), door);
}

/// **Few asleep are left asleep**: looking for who names them would cost more than they do.
#[test]
fn few_asleep_are_kept() {
    let mut journey = Journey::with_woods(&[WOOD]);
    let there = a_crowd_in_the_wood(&mut journey, 1_000);

    journey.leave(WOOD);
    journey.settle();

    assert_eq!(asleep(&journey, &there), there.len());
    assert_eq!(journey.sweeps_run, 0);
}

/// **No more asleep than alive are left asleep too**, until those alive are gone.
#[test]
fn no_more_asleep_than_alive_are_kept() {
    let mut journey = Journey::with_woods(&[WOOD]);
    let alive = crowd(journey.world(), CROWD + 500);
    let there = a_crowd_in_the_wood(&mut journey, CROWD);
    journey.leave(WOOD);
    journey.settle();
    assert_eq!(asleep(&journey, &there), CROWD);
    assert_eq!(journey.sweeps_run, 0);

    for one in alive {
        assert!(journey.world().despawn(one));
    }
    journey.settle();

    assert_eq!(asleep(&journey, &there), 0);
}

/// Has the entity `holder` hold a list of all of `named`.
fn remember(world: &mut World, holder: EntityId, named: &[EntityId]) {
    let all = PackedField {
        name: "all".to_owned(),
        kind: FieldKind::Value,
        default: ScriptValue::Null,
    };
    let declared = world.register_runtime_component(RuntimeComponentDecl {
        name: "Memory".to_owned(),
        domain: SemanticDomain::Script,
        provenance: ComponentProvenance::Authored,
        resumable: false,
        layout: PackedLayout::new(vec![all]).expect("a valid layout"),
    });
    let key = declared.expect("`Memory` registers");
    let named = named.iter().map(|one| ScriptValue::Entity(*one)).collect();
    let held = ScriptValue::Struct(vec![("all".to_owned(), ScriptValue::Array(named))]);
    let given = world.add_runtime_component(holder, key, &held);
    given.expect("it takes the list");
}

/// **Ids that are all named are looked at once**, and not again until twice as many sleep.
#[test]
fn ids_all_named_are_not_looked_at_again_and_again() {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    let holder = stand(journey.world(), "Holder", 0.0);
    let there = a_crowd_in_the_wood(&mut journey, CROWD);
    remember(journey.world(), holder, &there);
    journey.leave(WOOD);
    journey.settle();
    assert_eq!(journey.sweeps_run, 1);
    assert_eq!(asleep(&journey, &there), CROWD);

    for _ in 0..3 {
        journey.arrive(TOWN);
        journey.leave(TOWN);
    }

    assert_eq!(journey.sweeps_run, 1, "hardly more sleep than it left");
    assert_eq!(asleep(&journey, &there), CROWD);
}

/// A game that left the wood and its crowd, the search of who names them not run.
fn before_a_search() -> (Journey, Vec<EntityId>) {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    journey.sweeps_wait = true;
    let there = a_crowd_in_the_wood(&mut journey, CROWD);
    journey.leave(WOOD);
    assert_eq!(asleep(&journey, &there), CROWD);
    (journey, there)
}

/// **A search a zone landed during gives nothing back**: what the zone brought may name whom
/// nothing did.
#[test]
fn a_sweep_a_zone_landed_during_gives_nothing_back() {
    let (mut journey, there) = before_a_search();
    let filed = journey.sweeps_filed();
    assert_eq!(filed.len(), 1, "one search is filed");

    journey.arrive(TOWN);
    filed[0].run();
    journey.settle();

    assert_eq!(asleep(&journey, &there), CROWD);
    // One begun since the zone landed does.
    journey.sweeps_wait = false;
    journey.settle();
    assert_eq!(asleep(&journey, &there), 0);
}

/// **A search the world went back during gives nothing back.**
#[test]
fn a_sweep_the_world_went_back_during_gives_nothing_back() {
    let (mut journey, there) = before_a_search();
    let filed = journey.sweeps_filed();
    assert_eq!(filed.len(), 1, "one search is filed");
    journey.lay_a_checkpoint();
    filed[0].run();

    journey.go_back();

    assert_eq!(asleep(&journey, &there), CROWD);
}
