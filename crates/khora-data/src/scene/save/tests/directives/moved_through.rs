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

//! An entity that went through a level on its way to the last: one that is gone since, one that a
//! part of it left for elsewhere, one it could not go on from.

use super::moved::{
    before_and_after, hurt, to_the_attic, with_a_boss, without_the_boss, ATTIC, BOSS, CELLAR,
};
use super::*;

/// The last level the boss, or its horn, is of.
const BARN: u64 = 3;

/// The horn of the boss.
const HORN: u64 = 8;

/// Returns `files`, a horn on the boss of zone `n`, or on no one.
fn horned(files: &Files, n: u64, is_hung: bool) -> Files {
    files.editing(level_of(n), |world| {
        let horn = put(world, HORN, "Horn", 1.0);
        if is_hung {
            let boss = at(world, BOSS);
            assert!(world.set_parent(horn, Some(boss)));
        }
    })
}

/// Returns a game of `files` whose player saw the cellar alone, and changed its boss.
fn played_in_the_cellar(files: &Files) -> Game {
    let mut game = Game::in_the_house(files);
    game.open(CELLAR);
    hurt(&mut game);
    game
}

/// Opens the barn of `game`, left or never seen.
fn open_the_barn(game: &mut Game) {
    let barn = ZoneId::of_level(asset(level_of(BARN)));
    let zone = match game.zones.closed.contains_key(&barn) {
        true => barn,
        false => zone(BARN),
    };
    game.open_as(zone, level_of(BARN));
}

/// **An entity goes through a level whose file is gone since**, a value forgotten there being the
/// studio's; the save keeps nothing of that level.
#[test]
fn an_entity_goes_through_a_level_that_is_gone() {
    let [before, between] = before_and_after();
    let mut after = with_a_boss(&without_the_boss(&between, ATTIC), BARN, 60.0, "Barn boss");
    let attic = asset(level_of(ATTIC));
    after.levels.remove(&attic).expect("a level");
    let healed = forget("healed", level_of(ATTIC), id(BOSS), "RigidBody", MASS);
    let onward = moved("onward", id(BOSS), level_of(ATTIC), level_of(BARN));
    let today = saying(&after, &[to_the_attic(), healed, onward]);

    let mut game = Game::load(&played_in_the_cellar(&before).save(), &today, &[]);

    assert_eq!(unmet(&game), []);
    let save = game.save();
    assert_eq!(noted(&save), ["healed", "onward", "upstairs"]);
    let read = SaveFile::read(&save).expect("it reads");
    let known = [HOUSE, level_of(CELLAR), level_of(BARN)].map(asset);
    let mut zones = read.zones.iter();
    assert!(zones.all(|saved| known.contains(&saved.level)));
    open_the_barn(&mut game);
    let boss = called(&game, "Barn boss");
    assert_eq!(state(&game, boss), (60.0, PLAYED.1, "Barn boss"));
}

/// **A part that went on alone is found where it went**, the one it was hung from where that one
/// stayed.
#[test]
fn a_part_that_went_on_alone_is_found_where_it_went() {
    let [before, after] = before_and_after();
    let before = horned(&before, CELLAR, true);
    let after = horned(&after, BARN, false);
    let alone = moved("alone", id(HORN), level_of(ATTIC), level_of(BARN));
    let today = saying(&after, &[to_the_attic(), alone]);
    let mut game = played_in_the_cellar(&before);
    let horn = called(&game, "Horn");
    assert!(game.world.set_component(horn, placed(PLAYED.1)));

    let mut game = Game::load(&game.save(), &today, &[]);

    assert_eq!(unmet(&game), []);
    let mut said = game.said.iter();
    assert!(!said.any(|entry| entry.kind == ReportKind::RemovedFromScene));
    open_the_barn(&mut game);
    let horn = called(&game, "Horn");
    let place = game.world.get::<Transform>(horn).expect("a place");
    assert_eq!(place.translation, placed(PLAYED.1).translation);
}

/// **An entity that cannot go on stays where it was**: both moves are tried again, and done once
/// what stopped the second is no more.
#[test]
fn an_entity_that_cannot_go_on_stays_where_it_was() {
    let [before, between] = before_and_after();
    let after = with_a_boss(&without_the_boss(&between, ATTIC), BARN, 60.0, "Barn boss");
    let onward = moved("onward", id(BOSS), level_of(ATTIC), level_of(BARN));
    let today = saying(&after, &[to_the_attic(), onward]);
    // Two zones of the barn: none of them is the one.
    let mut game = played_in_the_cellar(&before);
    game.open(BARN);
    game.open_as(zone(9), level_of(BARN));

    let mut game = Game::load(&game.save(), &today, &[]);

    let names: Vec<&str> = unmet(&game).iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["upstairs", "onward"]);
    assert_eq!(noted(&game.save()), Vec::<String>::new());
    assert_eq!(directed(&game, "upstairs"), []);
}

/// Returns a save of `files`: the boss is in the house, and its horn, that left the cellar too, is
/// back in it, on the crate.
fn with_the_horn_back(files: &Files) -> SceneFile {
    let mut game = Game::in_the_house(files);
    [CELLAR, ATTIC].iter().for_each(|n| game.open(*n));
    let [boss, horn] = ["Boss", "Horn"].map(|name| called(&game, name));
    assert!(game.world.set_parent(horn, None));
    assert!(game.world.move_to_zone(horn, Some(zone(ATTIC))));
    assert!(game.world.move_to_zone(boss, None));
    let mut game = Game::load(&game.save(), files, &[]);
    let stays = the(&game, within(CELLAR, id(CRATE)));
    let horn = called(&game, "Horn");
    assert!(game.world.move_to_zone(horn, Some(zone(CELLAR))));
    assert!(game.world.set_parent(horn, Some(stays)));
    game.save()
}

/// **One that came back to its level, and that a directive hangs again where that level has it,
/// comes to the one it hung from**, gone elsewhere: moved with it, or its parent forgotten.
#[test]
fn one_back_in_its_level_comes_to_the_one_it_hangs_from() {
    let [before, after] = before_and_after();
    let [before, after] = [horned(&before, CELLAR, true), horned(&after, ATTIC, true)];
    let save = with_the_horn_back(&before);
    let parent = forget("hung", level_of(CELLAR), id(HORN), "Parent", None);
    for today in [
        saying(&after, &[to_the_attic()]),
        saying(&before, &[parent]),
    ] {
        let mut game = Game::load(&save, &today, &[]);

        assert_eq!(unmet(&game), []);
        let again = Game::load(&game.save(), &today, &[]);
        for game in [game, again] {
            let horn = called(&game, "Horn");
            let above = game.world.get::<Parent>(horn).expect("it hangs").0;
            assert_eq!(game.world.zone_of(horn), None);
            assert!(
                game.world.get::<RigidBody>(above).is_some(),
                "from the boss"
            );
        }
    }
}
