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

//! What an author hangs from one that left its level goes with it: once, and named as it was.

use khora_core::ecs::entity::EntityId;
use khora_data::ecs::World;

use super::authors::{above, authored, carry, known_in, live, reloaded};
use super::references::{aim_at, aimed_at};
use super::rig::{put, stand, zone_of_level, Journey};
use super::saved::save;

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// The numbers of the wood's own in its level, beside its trees.
const CRATE: u64 = 20;
const BOX: u64 = 25;
const LID: u64 = 30;

/// Which places are left as the game is saved.
const LEFT: [&[&str]; 4] = [&[], &[WOOD], &[TOWN], &[WOOD, TOWN]];

/// A game in a wood and a town, the wood with a crate and a lid, as `build` leaves it.
fn a_crate_and_a_lid(build: impl FnOnce(&mut World)) -> Journey {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    journey.levels.edit(WOOD, |world| {
        put(world, CRATE, "Crate", 20.0);
        put(world, LID, "Lid", 30.0);
        build(world);
    });
    for path in [WOOD, TOWN] {
        journey.arrive(path);
    }
    journey
}

/// Takes the one called `name` to the town.
fn to_town(journey: &mut Journey, name: &str) {
    let one = journey.the(name);
    carry(journey, one, Some(zone_of_level(TOWN)));
}

/// Hangs the entity numbered `one` from the one numbered `from`, in a level.
#[track_caller]
fn hang(world: &mut World, one: u64, from: u64) {
    let [one, from] = [one, from].map(|number| authored(world, number));
    assert!(world.set_parent(one, Some(from)));
}

/// Returns the game loaded from a save, its wood edited by `edit` since.
fn patched(journey: &mut Journey, edit: impl FnOnce(&mut World)) -> Journey {
    let file = save(journey, None);
    journey.levels.edit(WOOD, edit);
    reloaded(journey, &file, None).0
}

/// Returns what each of those called `name` hangs from.
fn hung(journey: &Journey, name: &str) -> Vec<Option<EntityId>> {
    let called = journey.called(name).into_iter();
    called.map(|one| above(journey, one)).collect()
}

/// **One that hung deeper beneath the crate goes with it** once its author hangs it from the
/// crate itself, what was between them having stayed.
#[test]
fn one_that_hung_from_what_stayed_goes_with_what_left() {
    for left in LEFT {
        let mut journey = a_crate_and_a_lid(|world| {
            put(world, BOX, "Box", 25.0);
            hang(world, BOX, CRATE);
            hang(world, LID, BOX);
        });
        let [box_, tree] = [BOX, 2].map(|number| live(&journey, known_in(WOOD, number)));
        assert!(journey.world().set_parent(box_, Some(tree)));
        to_town(&mut journey, "Crate");
        for path in left {
            journey.leave(path);
        }

        let mut again = patched(&mut journey, |world| hang(world, LID, CRATE));
        for path in left {
            again.arrive(path);
        }

        let crate_ = Some(again.the("Crate"));
        assert_eq!(hung(&again, "Lid"), [crate_], "left: {left:?}");
    }
}

/// **One hung from another that left before it is**, as if the two had left at once.
#[test]
fn one_that_left_later_hangs_from_the_other_as_its_author_has_it() {
    for wood_is_left_between in [false, true] {
        let mut journey = a_crate_and_a_lid(|_| {});
        to_town(&mut journey, "Crate");
        if wood_is_left_between {
            journey.leave(WOOD);
            journey.arrive(WOOD);
        }
        to_town(&mut journey, "Lid");

        let again = patched(&mut journey, |world| hang(world, LID, CRATE));

        let crate_ = Some(again.the("Crate"));
        let context = format!("the wood left between: {wood_is_left_between}");
        assert_eq!(hung(&again, "Lid"), [crate_], "{context}");
    }
}

/// **One added to the crate is there as the town opens**, though the wood, whose level adds it,
/// was left again before.
#[test]
fn one_added_to_what_left_waits_for_it_while_its_level_is_left() {
    for wood_is_left in [false, true] {
        let mut journey = a_crate_and_a_lid(|_| {});
        to_town(&mut journey, "Crate");
        journey.leave(TOWN);
        let mut again = patched(&mut journey, |world| {
            put(world, BOX, "Box", 25.0);
            hang(world, BOX, CRATE);
        });

        if wood_is_left {
            again.leave(WOOD);
        }
        again.arrive(TOWN);

        let crate_ = Some(again.the("Crate"));
        let context = format!("the wood left: {wood_is_left}");
        assert_eq!(hung(&again, "Box"), [crate_], "{context}");
    }
}

/// **One the player destroyed stays so** when its author hangs it from the crate, whether its
/// own place is open or left as the crate's opens.
#[test]
fn one_destroyed_does_not_come_back_with_what_left() {
    for wood_is_left in [true, false] {
        let mut journey = a_crate_and_a_lid(|_| {});
        to_town(&mut journey, "Crate");
        let lid = journey.the("Lid");
        assert!(journey.world().despawn(lid));
        journey.leave(TOWN);
        if wood_is_left {
            journey.leave(WOOD);
        }

        let mut again = patched(&mut journey, |world| hang(world, LID, CRATE));
        again.arrive(TOWN);

        assert_eq!(hung(&again, "Lid"), [], "the wood left: {wood_is_left}");
    }
}

/// **Who names one that goes with the crate names it still**, once the crate's place opens.
#[test]
fn one_that_goes_with_what_left_is_named_still() {
    for left in LEFT {
        let mut journey = a_crate_and_a_lid(|_| {});
        to_town(&mut journey, "Crate");
        let guard = stand(journey.world(), "Guard", 0.0);
        assert!(journey.world().move_to_zone(guard, None));
        let lid = journey.the("Lid");
        aim_at(journey.world(), guard, lid);
        for path in left {
            journey.leave(path);
        }

        let mut again = patched(&mut journey, |world| hang(world, LID, CRATE));
        for path in left {
            again.arrive(path);
        }

        let aimed = aimed_at(&again.engine.world, again.the("Guard"));
        assert_eq!(aimed, again.the("Lid"), "left: {left:?}");
    }
}
