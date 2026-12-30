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

//! Whom everyone names in a game loaded: a key and the door of a place left, the player.

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;

use super::references::{aim_at, aimed_at};
use super::rig::{make_traveller, put, stand, zone_of_level, Journey};
use super::saved::{another, load, loaded, save};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";
const CAVE: &str = "levels/cave.kscene";

/// Entities enough, asleep, for the ids no one names to be looked for: past 4,096.
const CROWD: usize = 4_500;

/// A game whose key names the wood's first tree, its door, which names the key; the wood's
/// second tree and the town's first name one another. The wood and the town are left.
fn with_a_key(sheets_wait: bool) -> Journey {
    let mut journey = Journey::with_woods(&[WOOD, TOWN, CAVE]);
    journey.sheets_wait = sheets_wait;
    let key = stand(journey.world(), "Key", 0.0);
    journey.arrive(WOOD);
    journey.arrive(TOWN);
    let [door, near] = ["Tree 1", "Tree 2"].map(|name| tree(&journey, WOOD, name));
    let far = tree(&journey, TOWN, "Tree 1");
    for (one, whom) in [(key, door), (door, key), (near, far), (far, near)] {
        aim_at(journey.world(), one, whom);
    }
    journey.walk(door, 10.0);
    journey.walk(far, 20.0);
    journey.leave(WOOD);
    journey.leave(TOWN);
    journey
}

/// Returns the entity called `name` of the level at `path`.
#[track_caller]
fn tree(journey: &Journey, path: &str, name: &str) -> EntityId {
    journey.the_one_of(zone_of_level(path), name)
}

/// Returns whom the entity called `name` of the level at `path` aims at.
#[track_caller]
fn aim_of(journey: &Journey, path: &str, name: &str) -> EntityId {
    aimed_at(&journey.engine.world, tree(journey, path, name))
}

/// **A key opens its door after a load**: the door sleeps, and is there with what was done to it
/// once its place opens; so do the door's own key and two trees of two places left, whichever
/// opens first. Those nothing names take no id.
#[test]
fn a_key_opens_its_door_after_a_load() {
    for (sheets_wait, order) in [
        (false, [WOOD, TOWN]),
        (false, [TOWN, WOOD]),
        (true, [WOOD, TOWN]),
        (true, [TOWN, WOOD]),
    ] {
        let context = format!("sheets wait: {sheets_wait}, {order:?}");
        let mut journey = with_a_key(sheets_wait);
        let save = save(&mut journey, None);

        let mut again = loaded(&journey, &save, None);

        let key = again.the("Key");
        let door = aimed_at(&again.engine.world, key);
        assert!(again.world().is_asleep(door), "{context}");
        assert!(!again.world().contains(door), "{context}");
        let asleep = again.world().asleep_count();
        assert!(asleep <= 3, "{context}: {asleep} sleep, three are named");
        for _ in 0..200 {
            assert_ne!(again.world().spawn(()), door, "{context}");
        }

        again.arrive(order[0]);
        let (first, other) = match order {
            [WOOD, _] => ("Tree 2", "Tree 1"),
            _ => ("Tree 1", "Tree 2"),
        };
        let whom = aim_of(&again, order[0], first);
        assert!(again.world().is_asleep(whom), "{context}: not there yet");
        again.arrive(order[1]);
        assert_eq!(whom, tree(&again, order[1], other), "{context}");
        assert_eq!(door, tree(&again, WOOD, "Tree 1"), "{context}");
        assert_eq!(aim_of(&again, WOOD, "Tree 1"), key, "{context}");
        let [near, far] = [(WOOD, "Tree 2"), (TOWN, "Tree 1")]
            .map(|(path, name)| (tree(&again, path, name), aim_of(&again, path, name)));
        assert_eq!((near.1, far.1), (far.0, near.0), "{context}");
        assert_eq!((again.x(door), again.x(far.0)), (10.0, 20.0), "{context}");
        assert_eq!(again.world().asleep_count(), 0, "{context}");
    }
}

/// Puts in a level a hero of its own, called "Double", and a sign that aims at it.
fn put_a_sign(world: &mut khora_data::ecs::World) {
    let double = put(world, 9, "Double", 5.0);
    make_traveller(world, double, "hero");
    let sign = put(world, 8, "Sign", 8.0);
    aim_at(world, sign, double);
}

/// **A traveller made in play is who everyone named after a load**: one of a zone open, one of a
/// zone left, and one an author put since in either level, who names it by its name alone.
#[test]
fn a_traveller_is_named_after_a_load() {
    for edited_since in [false, true] {
        let context = format!("edited since: {edited_since}");
        let mut journey = Journey::with_woods(&[WOOD, TOWN]);
        let hero = stand(journey.world(), "Hero", 0.0);
        make_traveller(journey.world(), hero, "hero");
        for path in [TOWN, WOOD] {
            journey.arrive(path);
            let guard = tree(&journey, path, "Tree 1");
            aim_at(journey.world(), guard, hero);
            aim_at_back(&mut journey, path, hero);
            if path == TOWN {
                journey.leave(TOWN);
            }
        }
        let known = journey.world().persistent_id(hero);
        let save = save(&mut journey, None);
        if edited_since {
            for path in [WOOD, TOWN] {
                journey.levels.edit(path, put_a_sign);
            }
        }

        let mut again = loaded(&journey, &save, None);
        again.arrive(TOWN);

        let hero = again.the("Hero");
        assert_eq!(again.world().persistent_id(hero), known, "{context}");
        assert!(again.called("Double").is_empty(), "{context}: one hero");
        let name = PersistentId::named("traveller:hero");
        assert_eq!(again.engine.world.known_as(name), Some(hero), "{context}");
        for path in [WOOD, TOWN] {
            assert_eq!(aim_of(&again, path, "Tree 1"), hero, "{context}: {path}");
            if edited_since {
                assert_eq!(aim_of(&again, path, "Sign"), hero, "{context}: {path}");
            }
        }
    }
}

/// Has a companion of the hero, made in play too, named by the second tree of the level at `path`.
fn aim_at_back(journey: &mut Journey, path: &str, hero: EntityId) {
    let name = format!("Mate of {path}");
    let mate = stand(journey.world(), &name, 0.0);
    make_traveller(journey.world(), mate, &name);
    assert!(journey.world().set_parent(mate, Some(hero)));
    let second = tree(journey, path, "Tree 2");
    aim_at(journey.world(), second, mate);
}

/// **A companion of the hero is named after a load too**, each place its own.
#[test]
fn a_travellers_companion_is_named_after_a_load() {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    let hero = stand(journey.world(), "Hero", 0.0);
    make_traveller(journey.world(), hero, "hero");
    for path in [TOWN, WOOD] {
        journey.arrive(path);
        aim_at_back(&mut journey, path, hero);
    }
    journey.leave(TOWN);
    let save = save(&mut journey, None);

    let mut again = loaded(&journey, &save, None);
    again.arrive(TOWN);

    for path in [WOOD, TOWN] {
        let mate = again.the(&format!("Mate of {path}"));
        assert_eq!(aim_of(&again, path, "Tree 2"), mate);
    }
}

/// **The ids nobody names are given back in a game loaded**, but one only a place left names,
/// which no one entered since: the door is there under it.
#[test]
fn ids_loaded_asleep_are_given_back() {
    for sheets_wait in [false, true] {
        let mut journey = with_a_key(sheets_wait);
        let save = save(&mut journey, None);
        let mut again = loaded(&journey, &save, None);
        let near = PersistentId::within(zone_of_level(WOOD).as_id(), PersistentId::authored(2));
        let near = again.world().known_as(near).expect("the town names it");
        assert!(again.world().is_asleep(near));
        again.arrive(CAVE);
        let cave = Some(zone_of_level(CAVE));
        assert_eq!(again.engine.world.active_zone(), cave);
        let crowd: Vec<EntityId> = (0..CROWD).map(|_| again.world().spawn(())).collect();

        again.leave(CAVE);
        again.settle();

        assert_eq!(again.sweeps_run, 1);
        let world = again.world();
        assert!(!crowd.iter().any(|one| world.is_asleep(*one)));
        assert!(world.is_asleep(near), "the town's sheet names it");
        for path in [TOWN, WOOD] {
            again.arrive(path);
        }
        assert_eq!(tree(&again, WOOD, "Tree 2"), near);
        assert_eq!(aim_of(&again, TOWN, "Tree 1"), near);
    }
}

/// **A game saved and loaded over and over loses no id**: as many sleep, and the ids given to
/// new entities climb no higher.
#[test]
fn no_id_is_lost_over_many_saves_and_loads() {
    let mut journey = with_a_key(false);
    journey.arrive(CAVE);
    let mut again = another(&journey);
    let mut file = save(&mut journey, None);
    let mut seen = Vec::new();
    for _ in 0..8 {
        load(&mut again, &file, None);
        file = save(&mut again, None);
        let made: Vec<EntityId> = (0..50).map(|_| again.world().spawn(())).collect();
        let highest = made.iter().map(|one| one.index).max();
        for one in made {
            assert!(again.world().despawn(one));
        }
        let there = (again.world().asleep_count(), again.world().entity_count());
        seen.push((highest, there));
    }
    assert!(
        seen.iter().all(|(_, there)| *there == seen[0].1),
        "{seen:?}"
    );
    let (first, then) = seen.split_at(4);
    assert!(then.iter().max() <= first.iter().max(), "{seen:?}");
}
