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

//! Whom a saved game keeps as their level had them: those that left it and live, or sleep in a
//! place left; and what a checkpoint does to it.

use khora_data::ecs::Light;

use super::authors::{
    authored, carry, kept_away, known_in, live, name_of, put_player, reloaded, retitle, traveller,
};
use super::rig::{make_traveller, put, zone_of_level, Journey};
use super::saved::{assert_same_game, loaded, parts, save, start_in_the_house, HOUSE};
use crate::stamped_project::asset;

const WOOD: &str = "levels/wood.kscene";
const TOWN: &str = "levels/town.kscene";

/// Returns a game in a wood, which has a player and a horse that travel, and a town.
fn in_two_places() -> Journey {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    journey.levels.edit(WOOD, |world| {
        put_player(world);
        let horse = put(world, 8, "Horse", 6.0);
        make_traveller(world, horse, "horse");
    });
    for path in [WOOD, TOWN] {
        journey.arrive(path);
    }
    journey
}

/// Takes the wood's trees `trees` to the town.
fn take<const N: usize>(journey: &mut Journey, trees: [u64; N]) {
    for tree in trees {
        let tree = live(journey, known_in(WOOD, tree));
        carry(journey, tree, Some(zone_of_level(TOWN)));
    }
}

/// **Those that left are kept by the place they left**: its zone and its level; and the place
/// they went to tells whom it has.
#[test]
fn a_save_keeps_who_left_by_the_place_they_left() {
    for is_town_left in [false, true] {
        let mut journey = in_two_places();
        take(&mut journey, [1]);
        if is_town_left {
            journey.leave(TOWN);
        }
        let first = save(&mut journey, None);
        // Copied from one save to the next, the sheet of a place left tells it still.
        let second = save(&mut loaded(&journey, &first, None), None);
        for file in [first, second] {
            let all = [known_in(WOOD, 1), traveller("player"), traveller("horse")];
            assert_eq!(kept_away(&file), all.into());
            let save = parts(&file);
            for away in &save.away {
                let of = (away.home, away.level);
                assert_eq!(of, (Some(zone_of_level(WOOD)), asset(WOOD)));
            }
            let mut zones = save.zones.iter();
            let town = zones.find(|saved| saved.zone == zone_of_level(TOWN));
            let guests = &town.expect("it is in the save").guests;
            assert!(guests.contains(&known_in(WOOD, 1)), "{guests:?}");
        }
    }
}

/// **One gone and back in its level is its level's again**: a save keeps nothing more of it, and
/// what an author changes reaches it as any other.
#[test]
fn an_entity_back_in_its_level_is_the_levels() {
    let crate_ = known_in(WOOD, 1);
    for (is_wood_left_meanwhile, is_saved_meanwhile) in
        [(false, false), (false, true), (true, false), (true, true)]
    {
        let context = format!("left: {is_wood_left_meanwhile}, saved: {is_saved_meanwhile}");
        let mut journey = in_two_places();
        take(&mut journey, [1]);
        if is_wood_left_meanwhile {
            journey.leave(WOOD);
        }
        if is_saved_meanwhile {
            let file = save(&mut journey, None);
            assert!(kept_away(&file).contains(&crate_), "{context}");
            journey = loaded(&journey, &file, None);
        }
        if is_wood_left_meanwhile {
            journey.arrive(WOOD);
        }
        let tree = live(&journey, crate_);
        carry(&mut journey, tree, Some(zone_of_level(WOOD)));
        journey.walk(tree, 10.0);
        let file = save(&mut journey, None);
        let travellers = [traveller("player"), traveller("horse")];
        assert_eq!(kept_away(&file), travellers.into(), "{context}");
        journey.levels.edit(WOOD, |world| retitle(world, 1, "Oak"));

        let (again, report) = reloaded(&journey, &file, None);

        assert_eq!(report.entries, [], "{context}");
        assert_eq!(name_of(&again, crate_), "Oak", "{context}");
        let oak = again.the_one_of(zone_of_level(WOOD), "Oak");
        assert_eq!(again.x(oak), 10.0, "{context}");
    }
}

/// **The dead are not kept**, travellers or crates; one asleep in a place left is, save after
/// save, and an author reaches it once that place opens.
#[test]
fn the_dead_are_not_kept() {
    let sleeper = known_in(WOOD, 3);
    for is_wood_left in [false, true] {
        let context = format!("the wood left: {is_wood_left}");
        let mut journey = in_two_places();
        take(&mut journey, [1, 2, 3]);
        for dead in [known_in(WOOD, 1), traveller("horse")] {
            let dead = live(&journey, dead);
            assert!(journey.world().despawn(dead));
        }
        journey.leave(TOWN);
        if is_wood_left {
            journey.leave(WOOD);
        }
        let mut file = save(&mut journey, None);
        for _ in 0..3 {
            let kept = [known_in(WOOD, 2), sleeper, traveller("player")];
            assert_eq!(kept_away(&file), kept.into(), "{context}");
            file = save(&mut loaded(&journey, &file, None), None);
        }
        journey.levels.edit(WOOD, |world| {
            let tree = authored(world, 3);
            world.add_component(tree, Light::point()).expect("unlit");
        });

        let mut again = loaded(&journey, &file, None);
        again.arrive(TOWN);

        let tree = live(&again, sleeper);
        assert!(again.engine.world.get::<Light>(tree).is_some(), "{context}");
        // Destroyed there, it is kept no more.
        assert!(again.world().despawn(tree));
        assert!(!kept_away(&save(&mut again, None)).contains(&sleeper));
    }
}

/// **Going back forgets whom the game met since**: a player met again in another level follows
/// that one, not the level of what never was.
#[test]
fn going_back_forgets_what_was_noted_since() {
    let mut journey = Journey::with_woods(&[WOOD, TOWN]);
    for path in [WOOD, TOWN] {
        journey.levels.edit(path, |world| {
            put_player(world);
        });
    }
    journey.lay_a_checkpoint();
    journey.arrive(WOOD);
    journey.the("Player");
    journey.leave(WOOD);

    journey.go_back();

    assert!(kept_away(&save(&mut journey, None)).is_empty());
    journey.arrive(TOWN);
    let file = save(&mut journey, None);
    assert_eq!(kept_away(&file), [traveller("player")].into());
    for (path, name) in [(WOOD, "Hunter"), (TOWN, "Baker")] {
        journey.levels.edit(path, |world| retitle(world, 9, name));
    }
    let (again, _) = reloaded(&journey, &file, None);
    assert_eq!(name_of(&again, traveller("player")), "Baker");
}

/// **Going back finds whom the game had met then**, though another game took its place since:
/// what an author changed reaches them.
#[test]
fn going_back_finds_who_had_left_then() {
    let mut journey = in_two_places();
    journey.levels.author(HOUSE, |world| {
        put(world, 1, "Table", 1.0);
    });
    take(&mut journey, [1]);
    journey.leave(WOOD);
    let before = save(&mut journey, None);
    let then = kept_away(&before);
    assert!(!then.is_empty(), "the crate, the player and the horse");
    journey.lay_a_checkpoint();
    start_in_the_house(&mut journey);
    assert!(kept_away(&save(&mut journey, Some(HOUSE))).is_empty());

    journey.go_back();

    let file = save(&mut journey, None);
    assert_eq!(kept_away(&file), then);
    journey.levels.edit(WOOD, |world| {
        retitle(world, 1, "Oak");
        retitle(world, 9, "Hero");
    });
    let (mut again, _) = reloaded(&journey, &file, None);
    let names = [known_in(WOOD, 1), traveller("player")].map(|one| name_of(&again, one));
    assert_eq!(names, ["Oak", "Hero"]);
    let file = save(&mut again, None);
    let (mut last, report) = reloaded(&again, &file, None);
    assert_eq!(report.entries, []);
    assert_same_game(&mut last, &mut again, "once back");
}
