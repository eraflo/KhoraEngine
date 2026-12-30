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

//! What an author hangs from one that left its level, or among those hanging from it: whoever
//! was somewhere already stays, once, and the game still loads.

use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use khora_data::ecs::World;

use super::authors::{
    above, arrive_told, authored, beneath, carry, known_in, live, name_of, reloaded,
};
use super::rig::{put, stand, zone_of_level, Journey};
use super::saved::{another, save, try_load};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// The crate of the wood, by its number there.
const CRATE: u64 = 20;

/// The lid of the wood, by its number there.
const LID: u64 = 30;

/// Returns a game in a wood, which holds what `build` puts beside a crate and a lid, and a town
/// the crate was taken to.
fn with_a_crate(build: impl FnOnce(&mut World)) -> Journey {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    journey.levels.edit(WOOD, |world| {
        put(world, CRATE, "Crate", 20.0);
        put(world, LID, "Lid", 30.0);
        build(world);
    });
    for path in [WOOD, TOWN] {
        journey.arrive(path);
    }
    let taken = journey.the("Crate");
    carry(&mut journey, taken, Some(zone_of_level(TOWN)));
    journey
}

/// Has the author of the wood hang its entity `one` from `parent`.
fn author_hangs(journey: &Journey, one: u64, parent: u64) {
    journey.levels.edit(WOOD, |world| {
        let [one, parent] = [one, parent].map(|n| authored(world, n));
        assert!(world.set_parent(one, Some(parent)));
    });
}

/// Hangs the lid from the wood's second tree, at 77 there.
fn hang_the_lid(journey: &mut Journey) -> EntityId {
    let [lid, tree] = [LID, 2].map(|n| live(journey, known_in(WOOD, n)));
    assert!(journey.world().set_parent(lid, Some(tree)));
    journey.walk(lid, 77.0);
    lid
}

/// **A hanging of the author's that closes a loop with one of the player's is undone**: the game
/// loads. A pallet under a chest of the town's, the crate on the chest, then the pallet on the
/// crate.
#[test]
fn an_authors_hanging_never_makes_a_save_unreadable() {
    let mut journey = with_a_crate(|_| {});
    let town = Some(zone_of_level(TOWN));
    let [crate_, lid] = ["Crate", "Lid"].map(|name| journey.the(name));
    carry(&mut journey, lid, town);
    let chest = stand(journey.world(), "Chest", 1.0);
    assert!(journey.world().move_to_zone(chest, town));
    assert!(journey.world().set_parent(chest, Some(lid)));
    assert!(journey.world().set_parent(crate_, Some(chest)));
    let file = save(&mut journey, None);
    author_hangs(&journey, LID, CRATE);

    let mut again = another(&journey);
    let report = try_load(&mut again, &file, None);

    assert!(report.is_ok(), "{report:?}");
    for name in ["Crate", "Lid", "Chest"] {
        again.the(name);
    }
}

/// **One an author hangs from what left does not vanish**: known already, it is somewhere still
/// once both places are open.
#[test]
fn one_hung_from_what_left_does_not_vanish() {
    let mut journey = with_a_crate(|_| {});
    for path in [WOOD, TOWN] {
        journey.leave(path);
    }
    author_hangs(&journey, LID, CRATE);

    for path in [TOWN, WOOD] {
        journey.arrive(path);
    }

    assert_eq!(journey.called("Lid").len(), 1);
}

/// **One an author hangs from what left is in one place**, though the place it is of and the one
/// that went to open at once.
#[test]
fn one_hung_from_what_left_is_there_once() {
    let mut journey = with_a_crate(|_| {});
    hang_the_lid(&mut journey);
    for path in [WOOD, TOWN] {
        journey.leave(path);
    }
    let file = save(&mut journey, None);
    author_hangs(&journey, LID, CRATE);
    let (mut again, _) = reloaded(&journey, &file, None);

    let filed = [TOWN, WOOD].map(|path| again.open(path));
    again.settle();

    for ticket in filed {
        again.engine.assert_landed(ticket);
    }
    assert_eq!(again.called("Lid").len(), 1);
}

/// **One the player hung elsewhere in its place stays there**, whatever its author hangs it from
/// since, that place open or left as the game is saved.
#[test]
fn one_the_player_hung_in_its_place_stays_there() {
    for is_wood_left in [false, true] {
        let mut journey = with_a_crate(|_| {});
        hang_the_lid(&mut journey);
        if is_wood_left {
            journey.leave(WOOD);
        }
        let file = save(&mut journey, None);
        author_hangs(&journey, LID, CRATE);

        let (mut again, _) = reloaded(&journey, &file, None);
        if is_wood_left {
            arrive_told(&mut again, WOOD);
        }

        let context = format!("the wood left: {is_wood_left}");
        let [lid, tree] = [LID, 2].map(|n| live(&again, known_in(WOOD, n)));
        assert_eq!(again.x(lid), 77.0, "{context}");
        assert_eq!(above(&again, lid), Some(tree), "{context}");
    }
}

/// Returns the names of those that hang from `one`, in order.
fn names_beneath(journey: &Journey, one: PersistentId) -> Vec<String> {
    let ids = beneath(journey, live(journey, one)).into_iter();
    let ids = ids.map(|child| journey.engine.world.persistent_id(child));
    ids.map(|id| name_of(journey, id.expect("alive"))).collect()
}

/// **The order an author gives those that hang from one is followed wherever it is**, one put
/// between two others included.
#[test]
fn the_order_an_author_gives_is_followed() {
    for is_taken in [false, true] {
        let mut journey = Journey::with_woods(&[WOOD, TOWN]);
        journey.levels.edit(WOOD, |world| {
            let shelf = put(world, 40, "Shelf", 0.0);
            for (n, name) in [(41, "A"), (42, "B")] {
                let one = put(world, n, name, 0.0);
                assert!(world.set_parent(one, Some(shelf)));
            }
        });
        for path in [WOOD, TOWN] {
            journey.arrive(path);
        }
        if is_taken {
            let shelf = journey.the("Shelf");
            carry(&mut journey, shelf, Some(zone_of_level(TOWN)));
        }
        let file = save(&mut journey, None);
        journey.levels.edit(WOOD, |world| {
            let new = put(world, 43, "New", 0.0);
            let [shelf, a, b] = [40, 41, 42].map(|n| authored(world, n));
            for one in [a, b] {
                assert!(world.set_parent(one, None));
            }
            for one in [b, new, a] {
                assert!(world.set_parent(one, Some(shelf)));
            }
        });

        let (again, _) = reloaded(&journey, &file, None);

        let names = names_beneath(&again, known_in(WOOD, 40));
        assert_eq!(names, ["B", "New", "A"], "taken: {is_taken}");
    }
}
