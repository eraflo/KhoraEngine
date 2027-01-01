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

//! An entity that changed level more than once since a save: it is found in the last, whichever of
//! the moves the save knows.

use super::moved::{
    assert_upstairs, before_and_after, hurt, to_the_attic, with_a_boss, without_the_boss, ATTIC,
    BOSS, CELLAR,
};
use super::*;

/// The last level the boss is of, that of zone 3.
const BARN: u64 = 3;

/// Returns the files of three patches: the boss in the cellar, in the attic, then in the barn.
fn from_level_to_level() -> [Files; 3] {
    let [first, second] = before_and_after();
    let third = with_a_boss(&without_the_boss(&second, ATTIC), BARN, 60.0, "Barn boss");
    [first, second, third]
}

/// Returns the directives of both moves, in the order they were written.
fn both_moves() -> [String; 2] {
    let onward = moved("onward", id(BOSS), level_of(ATTIC), level_of(BARN));
    [to_the_attic(), onward]
}

/// Returns the zone of `game` opened, or left, from the level of zone `n`.
fn zone_from(game: &Game, n: u64) -> ZoneId {
    let of_level = ZoneId::of_level(asset(level_of(n)));
    match game.zones.closed.contains_key(&of_level) {
        true => of_level,
        false => zone(n),
    }
}

/// Opens every zone `game` left, and the barn if it was never.
fn open_all(game: &mut Game) {
    for n in [CELLAR, ATTIC, BARN] {
        let one = zone_from(game, n);
        if !game.zones.open.iter().any(|open| open.zone == one) {
            game.open_as(one, level_of(n));
        }
    }
}

/// Fails unless the one boss of `game` is that of the barn, as the player left it.
#[track_caller]
fn assert_in_the_barn(game: &Game, barn: ZoneId, what: &str) {
    let boss = called(game, "Barn boss");
    let expected = (PLAYED.0, PLAYED.1, "Barn boss");
    assert_eq!(state(game, boss), expected, "{what}");
    assert_eq!(game.world.zone_of(boss), Some(barn), "{what}");
    let known = PersistentId::within(barn.as_id(), id(BOSS));
    assert_eq!(game.world.persistent_id(boss), Some(known), "{what}");
    for former in ["Boss", "Attic boss"] {
        assert_eq!(all_called(game, former), [], "{what}");
    }
}

/// **A save older than two moves in a row goes to the last level**, whether the one between was
/// open, left or never seen, the last one too; the second then has nothing to do.
#[test]
fn a_save_older_than_two_moves_goes_to_the_last_level() {
    let [before, _, after] = from_level_to_level();
    let today = saying(&after, &both_moves());
    // The zones opened besides the cellar, and those left since.
    let cases: [(&[u64], &[u64]); 5] = [
        (&[ATTIC, BARN], &[]),
        (&[ATTIC, BARN], &[ATTIC]),
        (&[ATTIC, BARN], &[ATTIC, BARN]),
        (&[BARN], &[]),
        (&[], &[]),
    ];
    for (opened, left) in cases {
        let what = format!("opened: {opened:?}, left: {left:?}");
        let mut game = Game::in_the_house(&before);
        game.open(CELLAR);
        opened.iter().for_each(|n| game.open(*n));
        hurt(&mut game);
        left.iter().for_each(|n| game.leave(*n));

        let mut game = Game::load(&game.save(), &today, &[]);

        assert_eq!(unmet(&game), [], "{what}");
        assert!(!directed(&game, "upstairs").is_empty(), "{what}");
        assert_eq!(directed(&game, "onward"), [], "{what}");
        let again = game.save();
        assert_eq!(noted(&again), ["onward", "upstairs"], "{what}");
        for mut game in [game, Game::load(&again, &today, &[])] {
            let barn = zone_from(&game, BARN);
            open_all(&mut game);
            assert_in_the_barn(&game, barn, &what);
        }
    }
}

/// **A save that knows the first move follows the second alone**, from the level between, open or
/// left.
#[test]
fn a_save_that_knows_the_first_move_follows_the_second() {
    let [before, between, after] = from_level_to_level();
    let both = both_moves();
    for is_left in [false, true] {
        let mut game = Game::start(&before);
        hurt(&mut game);
        if is_left {
            game.leave(ATTIC);
        }
        let first = saying(&between, &both[..1]);
        let save = Game::load(&game.save(), &first, &[]).save();
        assert_eq!(noted(&save), ["upstairs"], "left: {is_left}");

        let mut game = Game::load(&save, &saying(&after, &both), &[]);

        assert_eq!(unmet(&game), [], "left: {is_left}");
        assert_eq!(directed(&game, "upstairs"), [], "left: {is_left}");
        assert!(!directed(&game, "onward").is_empty(), "left: {is_left}");
        open_all(&mut game);
        assert_in_the_barn(&game, zone(BARN), &format!("left: {is_left}"));
    }
}

/// **One that comes back is where it was**: an older save has nothing to do, one that knows the
/// first move follows it back.
#[test]
fn one_that_comes_back_to_its_level_is_there() {
    let [before, between] = before_and_after();
    let there = to_the_attic();
    let back = moved("downstairs", id(BOSS), level_of(ATTIC), level_of(CELLAR));
    let mut game = Game::start(&before);
    hurt(&mut game);
    let save = game.save();
    let first = saying(&between, std::slice::from_ref(&there));
    let mut upstairs = Game::load(&save, &first, &[]);
    assert_upstairs(&upstairs);
    let knowing = upstairs.save();
    let today = saying(&before, &[there, back]);
    for (what, save, is_told) in [("older", save, false), ("knowing", knowing, true)] {
        let mut game = Game::load(&save, &today, &[]);

        assert_eq!(unmet(&game), [], "{what}");
        let told = ["upstairs", "downstairs"].map(|name| !directed(&game, name).is_empty());
        assert_eq!(told, [false, is_told], "{what}");
        let boss = called(&game, "Boss");
        assert_eq!(state(&game, boss), (PLAYED.0, PLAYED.1, "Boss"), "{what}");
        assert_eq!(game.world.zone_of(boss), Some(zone(CELLAR)), "{what}");
        assert_eq!(all_called(&game, "Attic boss"), [], "{what}");
        assert_eq!(noted(&game.save()), ["downstairs", "upstairs"], "{what}");
    }
}

/// **A value forgotten between two moves is forgotten**, of a save older than both as of one that
/// knows the first: they are done in the order of their file.
#[test]
fn a_value_forgotten_between_two_moves_is_forgotten() {
    let [before, between, after] = from_level_to_level();
    let [there, onward] = both_moves();
    let healed = forget("healed", level_of(ATTIC), id(BOSS), "RigidBody", MASS);
    let mut game = Game::start(&before);
    hurt(&mut game);
    let save = game.save();
    let first = saying(&between, std::slice::from_ref(&there));
    let knowing = Game::load(&save, &first, &[]).save();
    let today = saying(&after, &[there, healed, onward]);
    for (what, save) in [("knows the first", knowing), ("knows none", save)] {
        let mut game = Game::load(&save, &today, &[]);
        game.open(BARN);

        assert_eq!(unmet(&game), [], "{what}");
        let boss = called(&game, "Barn boss");
        assert_eq!(state(&game, boss), (60.0, PLAYED.1, "Barn boss"), "{what}");
    }
}

/// **A move that finds nothing to do is noted**, though the player met the entity in its new level:
/// his save says nothing of it in the former one.
#[test]
fn a_move_from_a_level_that_says_nothing_has_nothing_to_do() {
    let before = with_a_boss(&Files::new(), CELLAR, 8.0, "Boss");
    let before = with_a_boss(&before, ATTIC, 40.0, "Attic boss");
    let after = without_the_boss(&before, CELLAR);
    // No body fell asleep yet: the save says nothing of the cellar's.
    let mut game = Game::in_the_house(&before);
    [CELLAR, ATTIC].iter().for_each(|n| game.open(*n));
    play(&mut game, within(ATTIC, id(BOSS)));

    let mut game = Game::load(&game.save(), &saying(&after, &[to_the_attic()]), &[]);

    assert_eq!(unmet(&game), []);
    assert_eq!(directed(&game, "upstairs"), []);
    assert_eq!(state(&game, the(&game, within(ATTIC, id(BOSS)))), PLAYED);
    assert_eq!(noted(&game.save()), ["upstairs"]);
}

/// Returns the one boss of `game`, whatever a level calls it.
#[track_caller]
fn the_boss(game: &Game) -> EntityId {
    let names = ["Boss", "Attic boss", "Barn boss"];
    let found: Vec<_> = names
        .iter()
        .flat_map(|name| all_called(game, name))
        .collect();
    let [one] = found[..] else {
        panic!("{} bosses, not one", found.len());
    };
    one
}

/// **One the player had carried into the level between is as the last level says**, but what he
/// changed: its zone open, or left and opened later.
#[test]
fn one_carried_to_the_level_between_is_as_the_last_level_says() {
    let [before, _, after] = from_level_to_level();
    for (between, zone_there) in [(level_of(ATTIC), Some(zone(ATTIC))), (HOUSE, None)] {
        let there = moved("upstairs", id(BOSS), level_of(CELLAR), between);
        let onward = moved("onward", id(BOSS), between, level_of(BARN));
        let today = saying(&after, &[there, onward]);
        for is_left in [false, true] {
            let mut game = Game::start(&before);
            game.open(BARN);
            let boss = the(&game, within(CELLAR, id(BOSS)));
            assert!(game.world.move_to_zone(boss, zone_there));
            if is_left {
                game.leave(BARN);
            }

            let mut game = Game::load(&game.save(), &today, &[]);
            open_all(&mut game);

            let boss = state(&game, the_boss(&game));
            let what = format!("through {between}, the barn left: {is_left}");
            assert_eq!(boss, (60.0, 30.0, "Barn boss"), "{what}");
        }
    }
}

/// **A part the player hung in the level between is in the zone of its parent**, if it has one.
#[test]
fn a_part_hung_in_the_level_between_is_in_the_zone_of_its_parent() {
    let horned = |files: &Files, n| {
        files.editing(level_of(n), |world| {
            let boss = at(world, BOSS);
            let horn = put(world, 8, "Horn", 1.0);
            assert!(world.set_parent(horn, Some(boss)));
        })
    };
    let [before, _, after] = from_level_to_level();
    let mut game = Game::start(&horned(&before, CELLAR));
    game.open(BARN);
    let horn = called(&game, "Horn");
    let stays = the(&game, within(ATTIC, id(CRATE)));
    assert!(game.world.set_parent(horn, None));
    assert!(game.world.move_to_zone(horn, Some(zone(ATTIC))));
    assert!(game.world.set_parent(horn, Some(stays)));
    let today = saying(&horned(&after, BARN), &both_moves());

    let game = Game::load(&game.save(), &today, &[]);

    assert_eq!(unmet(&game), []);
    let horn = called(&game, "Horn");
    if let Some(Parent(above)) = game.world.get::<Parent>(horn) {
        let zones = [horn, *above].map(|one| game.world.zone_of(one));
        assert_eq!(zones[0], zones[1], "its zone, and that of its parent");
    }
}

/// **One the player hung from its own part, in a level between, is in a tree still**: the part he
/// had hung from what stays there hangs from no one, and the game loads.
#[test]
fn one_hung_from_its_own_part_in_the_level_between_loads() {
    let [before, _, after] = from_level_to_level();
    let horned = |files: &Files, n| {
        files.editing(level_of(n), |world| {
            let boss = at(world, BOSS);
            let horn = put(world, 8, "Horn", 1.0);
            let tip = put(world, 9, "Tip", 1.0);
            assert!(world.set_parent(horn, Some(boss)));
            assert!(world.set_parent(tip, Some(horn)));
        })
    };
    let mut game = Game::start(&horned(&before, CELLAR));
    let [horn, tip] = ["Horn", "Tip"].map(|name| called(&game, name));
    let stays = the(&game, within(ATTIC, id(CRATE)));
    assert!(game.world.set_parent(horn, None));
    assert!(game.world.move_to_zone(horn, Some(zone(ATTIC))));
    assert!(game.world.set_parent(tip, Some(stays)));
    assert!(game.world.set_parent(horn, Some(tip)));

    let mut game = Game::load(
        &game.save(),
        &saying(&horned(&after, BARN), &both_moves()),
        &[],
    );
    open_all(&mut game);

    assert_eq!(unmet(&game), []);
    let [horn, tip] = ["Horn", "Tip"].map(|name| called(&game, name));
    assert_eq!(game.world.get::<Parent>(horn), Some(&Parent(tip)));
    assert_eq!(game.world.get::<Parent>(tip), None);
}
