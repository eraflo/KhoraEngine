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

//! A player brought by a level, that level edited since by its author: what the author changed of
//! the player reaches it wherever it is, and what it did is kept.

use khora_core::ecs::ZoneId;
use khora_core::math::Vec3;
use khora_data::ecs::{Transform, World};

use super::authors::{
    above, arrive_told, authored, carry, disagreed, known_in, live, name_of, put_player, reloaded,
    retitle, traveller,
};
use super::rig::{make_traveller, placed, stand, zone_of_level, Journey};
use super::saved::{assert_same_game, in_the_house, loaded, save, start_in_the_house, HOUSE};

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// Where the player of the wood is, and the wood, as the game is saved.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Trip {
    /// In no zone, the wood still open.
    Near,
    /// In no zone, the wood left.
    Far,
    /// Aboard a boat of the town, the wood left.
    Aboard,
    /// Aboard what the wood itself holds.
    AtHome,
}

const TRIPS: [Trip; 4] = [Trip::Near, Trip::Far, Trip::Aboard, Trip::AtHome];

/// Returns a game in a town, whose player the wood brought and walked to 40, as `trip` says.
fn on(trip: Trip) -> Journey {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    journey.levels.edit(WOOD, |world| {
        put_player(world);
    });
    for path in [WOOD, TOWN] {
        journey.arrive(path);
    }
    let player = journey.the("Player");
    journey.walk(player, 40.0);
    let boat = match trip {
        Trip::Aboard => Some(TOWN),
        Trip::AtHome => Some(WOOD),
        Trip::Near | Trip::Far => None,
    };
    if let Some(of) = boat {
        let boat = journey.the_one_of(zone_of_level(of), "Tree 1");
        assert!(journey.world().set_parent(player, Some(boat)));
    }
    if matches!(trip, Trip::Far | Trip::Aboard) {
        journey.leave(WOOD);
    }
    journey
}

/// Makes the player of a level three times as large, and gives it the name `name`.
fn grow(world: &mut World, name: &str) {
    retitle(world, 9, name);
    let player = authored(world, 9);
    let mut place = *world.get::<Transform>(player).expect("placed");
    place.scale = Vec3::new(3.0, 3.0, 3.0);
    assert!(world.set_component(player, place));
}

/// **What an author changes of a player reaches it wherever it went**, beside what it did,
/// though both be of one component; the wood it came from open or left.
#[test]
fn a_patch_reaches_a_player_who_travelled() {
    for trip in TRIPS {
        let mut journey = on(trip);
        let zone = journey.engine.world.zone_of(journey.the("Player"));
        let file = save(&mut journey, None);
        journey.levels.edit(WOOD, |world| grow(world, "Hero"));

        let (mut again, report) = reloaded(&journey, &file, None);

        assert_eq!(name_of(&again, traveller("player")), "Hero", "{trip:?}");
        assert_eq!(report.entries, [], "{trip:?}");
        let player = again.the("Hero");
        let world = &again.engine.world;
        let place = world.get::<Transform>(player).expect("placed");
        assert_eq!((place.translation.x, place.scale.x), (40.0, 3.0));
        assert_eq!(world.zone_of(player), zone, "{trip:?}");
        // The level it came from holds it no more than before.
        if matches!(trip, Trip::Far | Trip::Aboard) {
            again.arrive(WOOD);
        }
        assert_eq!(again.the("Hero"), player, "{trip:?}");
        assert!(again.called("Player").is_empty(), "{trip:?}");
    }
}

/// **What the author and the player both changed is the player's**, told once: not again by a
/// load of a save taken since.
#[test]
fn what_an_author_and_a_player_who_travelled_both_changed_is_told_once() {
    for trip in TRIPS {
        let mut journey = on(trip);
        let file = save(&mut journey, None);
        journey.levels.edit(WOOD, |world| {
            let player = authored(world, 9);
            assert!(world.set_component(player, placed(200.0)));
        });

        let (mut again, report) = reloaded(&journey, &file, None);

        assert_eq!(disagreed(&report), [traveller("player")], "{trip:?}");
        assert_eq!(again.x(again.the("Player")), 40.0, "{trip:?}");
        let file = save(&mut again, None);
        let (mut last, report) = reloaded(&again, &file, None);
        assert_eq!(report.entries, [], "{trip:?}");
        assert_same_game(&mut last, &mut again, &format!("{trip:?}"));
    }
}

/// **One patch after another reaches the player**, a load and a save between them, on another
/// value and on the same one.
#[test]
fn two_patches_in_a_row_reach_a_player() {
    for trip in TRIPS {
        let mut journey = on(trip);
        let first = save(&mut journey, None);
        journey.levels.edit(WOOD, |world| retitle(world, 9, "Hero"));
        let mut again = loaded(&journey, &first, None);
        let second = save(&mut again, None);
        journey.levels.edit(WOOD, |world| grow(world, "Knight"));

        let (last, report) = reloaded(&again, &second, None);

        assert_eq!(name_of(&last, traveller("player")), "Knight", "{trip:?}");
        assert_eq!(report.entries, [], "{trip:?}");
        let player = last.the("Knight");
        let place = last.engine.world.get::<Transform>(player);
        let place = place.expect("placed");
        assert_eq!((place.translation.x, place.scale.x), (40.0, 3.0));
    }
}

/// **A player follows the level that brought it**, not another that holds a player of that name.
#[test]
fn a_player_follows_the_level_that_brought_it() {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    for path in [WOOD, TOWN] {
        journey.levels.edit(path, |world| {
            put_player(world);
        });
    }
    for path in [WOOD, TOWN] {
        journey.arrive(path);
    }
    let file = save(&mut journey, None);
    journey
        .levels
        .edit(TOWN, |world| retitle(world, 9, "Baker"));
    let (again, report) = reloaded(&journey, &file, None);
    assert_eq!(name_of(&again, traveller("player")), "Player");
    assert_eq!(report.entries, []);

    journey
        .levels
        .edit(WOOD, |world| retitle(world, 9, "Hunter"));

    let (again, report) = reloaded(&journey, &file, None);
    assert_eq!(name_of(&again, traveller("player")), "Hunter");
    assert_eq!(report.entries, []);
}

/// **A player the game made is of no level**: what an author changes of their own by that name
/// does not reach it.
#[test]
fn a_player_made_in_play_follows_no_level() {
    let mut journey = Journey::with_woods(&[WOOD]);
    journey.levels.edit(WOOD, |world| {
        put_player(world);
    });
    let own = stand(journey.world(), "Own", 1.0);
    make_traveller(journey.world(), own, "player");
    journey.arrive(WOOD);
    let mut file = save(&mut journey, None);
    for name in ["Hero", "Knight"] {
        journey.levels.edit(WOOD, |world| grow(world, name));

        let (mut again, report) = reloaded(&journey, &file, None);

        assert_eq!(report.entries, [], "{name}");
        assert_eq!(again.x(again.the("Own")), 1.0, "{name}");
        assert!(again.called(name).is_empty(), "{name}");
        file = save(&mut again, None);
    }
}

/// **A player the house itself holds follows the house**, in it or aboard a boat of the wood,
/// whose level holds a player of that name too.
#[test]
fn a_player_of_the_house_follows_the_house() {
    for is_aboard in [false, true] {
        let mut journey = in_the_house(&[WOOD]);
        for path in [HOUSE, WOOD] {
            journey.levels.edit(path, |world| {
                put_player(world);
            });
        }
        start_in_the_house(&mut journey);
        journey.arrive(WOOD);
        let player = journey.the("Player");
        journey.walk(player, 40.0);
        let wood = is_aboard.then(|| zone_of_level(WOOD));
        if let Some(wood) = wood {
            let boat = journey.the_one_of(wood, "Tree 3");
            assert!(journey.world().set_parent(player, Some(boat)));
        }
        let file = save(&mut journey, Some(HOUSE));
        journey.levels.edit(HOUSE, |world| grow(world, "Squire"));
        journey.levels.edit(WOOD, |world| grow(world, "Hunter"));

        let (mut again, report) = reloaded(&journey, &file, Some(HOUSE));

        assert_eq!(report.entries, [], "aboard: {is_aboard}");
        let player = again.the("Squire");
        assert_eq!(again.x(player), 40.0);
        assert_eq!(again.engine.world.zone_of(player), wood);
        assert!(again.called("Hunter").is_empty(), "aboard: {is_aboard}");
        let boat = wood.map(|wood| again.the_one_of(wood, "Tree 3"));
        assert_eq!(above(&again, player), boat, "aboard: {is_aboard}");
        again.leave(WOOD);
        again.arrive(WOOD);
        assert_eq!(again.the("Squire"), player, "aboard: {is_aboard}");
    }
}

/// A game in a town, the wood it left having brought a player, at 40, and a crate now in the
/// town, at 10.
fn with_a_crate(is_wood_left: bool) -> Journey {
    let mut journey = on(Trip::Near);
    let [wood, town] = [WOOD, TOWN].map(zone_of_level);
    let tree = journey.the_one_of(wood, "Tree 1");
    carry(&mut journey, tree, Some(town));
    journey.walk(tree, 10.0);
    if is_wood_left {
        journey.leave(WOOD);
    }
    journey
}

/// **One an author took out of its level stays as it is**, nothing being said, a player or a
/// crate; put back and changed, what changed reaches it.
#[test]
fn a_player_gone_from_its_level_stays() {
    let crate_ = known_in(WOOD, 1);
    let town: Option<ZoneId> = Some(zone_of_level(TOWN));
    for is_wood_left in [false, true] {
        let context = format!("the wood left: {is_wood_left}");
        let mut journey = with_a_crate(is_wood_left);
        let mut file = save(&mut journey, None);
        let whole = journey.levels.read(WOOD);
        journey.levels.edit(WOOD, |world| {
            for n in [1, 9] {
                let one = authored(world, n);
                assert!(world.despawn(one));
            }
        });
        for _ in 0..2 {
            let (mut again, report) = reloaded(&journey, &file, None);
            assert_eq!(report.entries, [], "{context}");
            assert_same_game(&mut again, &mut journey, &context);
            file = save(&mut again, None);
        }

        journey.levels.write(WOOD, whole);
        journey.levels.edit(WOOD, |world| {
            retitle(world, 1, "Oak");
            retitle(world, 9, "Hero");
        });

        let (again, report) = reloaded(&journey, &file, None);
        let names = [crate_, traveller("player")].map(|known| name_of(&again, known));
        assert_eq!(names, ["Oak", "Hero"], "{context}");
        assert_eq!(report.entries, [], "{context}");
        let there = [crate_, traveller("player")].map(|known| live(&again, known));
        assert_eq!(there.map(|one| again.x(one)), [10.0, 40.0]);
        assert_eq!(again.engine.world.zone_of(there[0]), town, "{context}");
    }
}

/// **A zone a player rode in, left since, has let it off**: what an author changed reaches it
/// where it stands, not in the zone once open again.
#[test]
fn a_player_let_off_is_reached_out_of_the_zone() {
    let mut journey = on(Trip::Aboard);
    journey.leave(TOWN);
    let file = save(&mut journey, None);
    journey.levels.edit(WOOD, |world| retitle(world, 9, "Hero"));

    let (mut again, _) = reloaded(&journey, &file, None);
    let report = arrive_told(&mut again, TOWN);

    assert_eq!(report.entries, []);
    let player = again.the("Hero");
    assert_eq!(again.engine.world.zone_of(player), None);
    assert_eq!(above(&again, player), None);
    assert_eq!(again.x(player), 41.0, "off a boat at 1");
}
