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

//! Where an entity moved between levels is found: named from any place, in a level never opened,
//! and when it had left its level already.

use khora_macros::Component;

use super::moved::{
    assert_untied, assert_upstairs, before_and_after, hurt, to_the_attic, ATTIC, BOSS, CELLAR,
};
use super::*;
use crate::scene::lay_stamp;

/// The stamp of a rack that holds a shelf.
const RACK: &str = "stamps/rack.kstamp";

/// Whom an entity looks at.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Spatial)]
struct SaveGaze {
    at: Option<EntityId>,
}

/// **Whatever names it follows it**, from the place it was in, from the one it goes to, from
/// another, and from a zone left, opened later.
#[test]
fn whatever_names_it_follows_it() {
    let [before, after] = before_and_after();
    for n in [0, CELLAR, ATTIC, 3] {
        let mut game = Game::start(&before);
        game.open(3);
        let boss = hurt(&mut game);
        let place = (n > 0).then(|| zone(n));
        game.world.set_active_zone(place);
        let gaze = SaveGaze { at: Some(boss) };
        game.world.spawn((placed(0.0), Name::new("Watcher"), gaze));
        game.world.set_active_zone(None);
        game.leave(3);
        let save = game.save();

        let mut game = Game::load(&save, &saying(&after, &[to_the_attic()]), &[]);
        game.open(3);

        assert_upstairs(&game);
        let watcher = called(&game, "Watcher");
        assert_eq!(game.world.zone_of(watcher), place);
        let gaze = game.world.get::<SaveGaze>(watcher).expect("it looks");
        let boss = called(&game, "Attic boss");
        assert_eq!(gaze.at, Some(boss), "from place {n}");
    }
}

/// **One moved to a level the game never opened waits there**: the zone that level opens as is one
/// left, and the entity is in it as the player left it.
#[test]
fn one_moved_to_a_level_never_opened_is_there_once_it_opens() {
    let [before, after] = before_and_after();
    let mut game = Game::in_the_house(&before);
    game.open(CELLAR);
    hurt(&mut game);
    let save = game.save();
    let upstairs = ZoneId::of_level(asset(level_of(ATTIC)));

    let mut game = Game::load(&save, &saying(&after, &[to_the_attic()]), &[]);

    assert_eq!(all_called(&game, "Attic boss"), [], "its zone is not open");
    assert_eq!(all_called(&game, "Boss"), []);
    assert!(game.zones.closed.contains_key(&upstairs));
    let again = SaveFile::read(&game.save()).expect("it reads");
    let zones = again.zones.iter().map(|saved| (saved.zone, saved.is_open));
    let zones: Vec<_> = zones.collect();
    assert_eq!(zones, [(zone(CELLAR), true), (upstairs, false)]);
    game.open_as(upstairs, level_of(ATTIC));
    let boss = called(&game, "Attic boss");
    assert_eq!(state(&game, boss), (PLAYED.0, PLAYED.1, "Attic boss"));
    assert_eq!(game.world.zone_of(boss), Some(upstairs));
    let crates = all_called(&game, "Crate").len();
    assert_eq!(crates, 3, "the house's, the cellar's and the attic's");
}

/// **One the player had carried out of its level is of the new one**: there once, where it was
/// carried, told of what that level says of it, which brings no other, open or left.
#[test]
fn one_carried_elsewhere_is_of_its_new_level() {
    let [before, after] = before_and_after();
    for is_left in [false, true] {
        let mut game = Game::start(&before);
        let boss = hurt(&mut game);
        assert!(game.world.move_to_zone(boss, None));
        if is_left {
            game.leave(ATTIC);
        }
        let save = game.save();
        let mut without = Game::load(&save, &after, &[]);
        if is_left {
            without.open(ATTIC);
        }
        assert_eq!(all_called(&without, "Boss").len(), 1, "no directive");
        assert_eq!(all_called(&without, "Attic boss").len(), 1, "no directive");

        let mut game = Game::load(&save, &saying(&after, &[to_the_attic()]), &[]);
        if is_left {
            game.open(ATTIC);
        }

        assert_eq!(all_called(&game, "Boss"), [], "left: {is_left}");
        let boss = called(&game, "Attic boss");
        assert_eq!(state(&game, boss), (PLAYED.0, PLAYED.1, "Attic boss"));
        assert_eq!(game.world.zone_of(boss), None, "left: {is_left}");
        assert_eq!(unmet(&game), []);
        let again = Game::load(&game.save(), &saying(&after, &[to_the_attic()]), &[]);
        assert_eq!(all_called(&again, "Attic boss").len(), 1, "loaded again");
    }
}

/// **One that lives in a zone left goes to one left**, both opened later.
#[test]
fn one_of_a_zone_left_goes_to_a_zone_left() {
    let [before, after] = before_and_after();
    let mut game = Game::start(&before);
    hurt(&mut game);
    game.leave(CELLAR);
    game.leave(ATTIC);
    let save = game.save();

    let mut game = Game::load(&save, &saying(&after, &[to_the_attic()]), &[]);

    let told = directed(&game, "upstairs");
    assert!(!told.is_empty(), "told as the save is read");
    game.open(CELLAR);
    game.open(ATTIC);
    assert_upstairs(&game);
}

/// Lays a rack in place `n` of `game`, a zone or the game itself for 0; returns its root.
#[track_caller]
fn lay_a_rack(game: &mut Game, n: u64) -> EntityId {
    game.world.set_active_zone((n > 0).then(|| zone(n)));
    let rack = lay_stamp(&mut game.world, asset(RACK), &game.files).expect("it is laid");
    game.world.set_active_zone(None);
    rack
}

/// Has an entity the game makes in its house, called `Watcher`, look at `whom`.
fn watch(game: &mut Game, whom: EntityId) {
    let gaze = SaveGaze { at: Some(whom) };
    game.world.spawn((placed(0.0), Name::new("Watcher"), gaze));
}

/// Fails unless the watcher of `game` looks at the one entity called `name`.
#[track_caller]
fn assert_watched(game: &Game, name: &str, what: &str) {
    let gaze = game.world.get::<SaveGaze>(called(game, "Watcher"));
    let gaze = gaze.expect("it looks").at;
    assert_eq!(gaze, Some(called(game, name)), "{what}");
}

/// **A part of an imprint hung from it goes with it, and is named still**: whichever of the two
/// zones is left, the game loads.
#[test]
fn a_part_of_an_imprint_hung_from_it_is_named_still() {
    let [before, after] = before_and_after();
    for left in [vec![CELLAR], vec![ATTIC], vec![CELLAR, ATTIC]] {
        let mut game = Game::start(&before);
        let boss = hurt(&mut game);
        let rack = lay_a_rack(&mut game, CELLAR);
        assert!(game.world.set_parent(rack, Some(boss)));
        let shelf = called(&game, "Shelf");
        watch(&mut game, shelf);
        left.iter().for_each(|n| game.leave(*n));
        let save = game.save();

        let mut game = Game::load(&save, &saying(&after, &[to_the_attic()]), &[]);
        left.iter().for_each(|n| game.open(*n));

        assert_upstairs(&game);
        let shelf = called(&game, "Shelf");
        assert_eq!(game.world.zone_of(shelf), Some(zone(ATTIC)), "{left:?}");
        assert_watched(&game, "Shelf", &format!("left: {left:?}"));
    }
}

/// **An imprint carried elsewhere is whole where it was carried**: a part of it something names is
/// not in its new level too, and the game loads.
#[test]
fn an_imprint_carried_elsewhere_is_there_with_its_parts() {
    let files = Files::new();
    let [before, after] = [CELLAR, ATTIC].map(|n| {
        let mut files = files.clone().with_a_rack_in(level_of(n));
        let level = files.levels.get_mut(&asset(level_of(n)));
        let level = level.expect("a level");
        // One and the same rack in both.
        let former = std::mem::replace(&mut level.imprints[0].root, id(BOSS));
        let mut listed = level.entities.iter_mut();
        *listed.find(|one| **one == former).expect("listed") = id(BOSS);
        files
    });
    let mut game = Game::start(&before);
    game.open(3);
    let rack = called(&game, "Rack");
    assert!(game.world.move_to_zone(rack, Some(zone(3))));
    let shelf = called(&game, "Shelf");
    watch(&mut game, shelf);
    game.leave(3);
    game.leave(ATTIC);
    let save = game.save();

    let mut game = Game::load(&save, &saying(&after, &[to_the_attic()]), &[]);
    game.open(3);
    game.open(ATTIC);

    assert_eq!(unmet(&game), []);
    for name in ["Rack", "Shelf"] {
        let one = called(&game, name);
        assert_eq!(game.world.zone_of(one), Some(zone(3)), "{name}");
    }
    assert_watched(&game, "Shelf", "carried");
}

/// Returns `files`, a horn hung from the boss of the level of zone `n`, looking at it when
/// `is_looking`.
fn horned(files: &Files, n: u64, is_looking: bool) -> Files {
    files.editing(level_of(n), |world| {
        let boss = at(world, BOSS);
        let horn = put(world, 8, "Horn", 1.0);
        assert!(world.set_parent(horn, Some(boss)));
        if is_looking {
            let gaze = SaveGaze { at: Some(boss) };
            world.add_component(horn, gaze).expect("it had none");
        }
    })
}

/// **One carried elsewhere with what its level hangs from it is of its new level**, that one left
/// too: no one of them is in it.
#[test]
fn one_carried_elsewhere_with_its_parts_is_of_its_new_level() {
    let [before, after] = before_and_after();
    let (before, after) = (horned(&before, CELLAR, false), horned(&after, ATTIC, false));
    for is_left in [false, true] {
        let mut game = Game::start(&before);
        let boss = hurt(&mut game);
        assert!(game.world.move_to_zone(boss, None));
        if is_left {
            game.leave(ATTIC);
        }
        let save = game.save();

        let mut game = Game::load(&save, &saying(&after, &[to_the_attic()]), &[]);
        if is_left {
            game.open(ATTIC);
        }

        assert_eq!(unmet(&game), [], "left: {is_left}");
        let [boss, horn] = ["Attic boss", "Horn"].map(|name| called(&game, name));
        assert_eq!(state(&game, boss), (PLAYED.0, PLAYED.1, "Attic boss"));
        assert_eq!(game.world.get::<Parent>(horn), Some(&Parent(boss)));
        assert_eq!(game.world.zone_of(horn), None);
    }
}

/// Fails unless the entity called `name` still looks at the one called `whom`, both opened from
/// zones left, once `save` is loaded over `files` and saved again.
#[track_caller]
fn assert_looks_after_a_save(save: &SceneFile, files: &Files, name: &str, whom: &str) {
    let again = Game::load(save, files, &[]).save();

    let mut game = Game::load(&again, files, &[]);
    game.open(ATTIC);
    game.open(3);

    let gaze = game.world.get::<SaveGaze>(called(&game, name));
    let gaze = gaze.expect("it looks").at;
    assert_eq!(gaze, Some(called(&game, whom)), "{name} looks at {whom}");
}

/// **One carried to a zone left is named still by what goes to the new level**, once the game is
/// saved again and that zone opens last.
#[test]
fn one_carried_elsewhere_is_named_still_by_what_the_player_made() {
    let [before, after] = before_and_after();
    let (before, after) = (horned(&before, CELLAR, false), horned(&after, ATTIC, false));
    let mut game = Game::start(&before);
    game.open(3);
    let (boss, horn) = (hurt(&mut game), called(&game, "Horn"));
    assert!(game.world.set_parent(horn, None));
    assert!(game.world.move_to_zone(horn, Some(zone(3))));
    let gaze = SaveGaze { at: Some(horn) };
    game.world.add_component(boss, gaze).expect("it had none");
    game.leave(3);
    game.leave(ATTIC);

    let today = saying(&after, &[to_the_attic()]);
    assert_looks_after_a_save(&game.save(), &today, "Attic boss", "Horn");
}

/// **One carried to a zone left is named still by what its new level says**, once the game is
/// saved again and that zone opens last.
#[test]
fn one_carried_elsewhere_is_named_still_by_its_new_level() {
    let [before, after] = before_and_after();
    let (before, after) = (horned(&before, CELLAR, true), horned(&after, ATTIC, true));
    let mut game = Game::start(&before);
    game.open(3);
    let (boss, horn) = (hurt(&mut game), called(&game, "Horn"));
    assert!(game.world.set_parent(horn, None));
    assert!(game.world.move_to_zone(boss, Some(zone(3))));
    game.leave(3);
    game.leave(ATTIC);

    let today = saying(&after, &[to_the_attic()]);
    assert_looks_after_a_save(&game.save(), &today, "Horn", "Attic boss");
}

/// **What left its level naming it takes what its level says since**: the player never changed whom
/// it looks at, it is the author who did.
#[test]
fn one_carried_elsewhere_that_named_it_takes_its_levels_value() {
    let looking = |files: &Files, whom: u64| {
        files.editing(level_of(CELLAR), |world| {
            let gaze = SaveGaze {
                at: Some(at(world, whom)),
            };
            let one = at(world, CRATE);
            world.add_component(one, gaze).expect("it had none");
        })
    };
    let [before, after] = before_and_after();
    let (before, after) = (looking(&before, BOSS), looking(&after, 1));
    let mut game = Game::start(&before);
    hurt(&mut game);
    let known = within(CELLAR, id(CRATE));
    let one = the(&game, known);
    assert!(game.world.move_to_zone(one, None));
    let save = game.save();
    for files in [&after, &saying(&after, &[to_the_attic()])] {
        let game = Game::load(&save, files, &[]);

        let gaze = game.world.get::<SaveGaze>(the(&game, known));
        let floor = the(&game, within(CELLAR, id(1)));
        let what = files.directives.as_deref().unwrap_or("no directive");
        assert_eq!(gaze.expect("it looks").at, Some(floor), "{what}");
        let is_its = |entry: &&ReportEntry| entry.component.as_deref() == Some("SaveGaze");
        assert_eq!(game.said.iter().find(is_its), None, "{what}");
    }
}

/// **A part of an imprint the player laid hangs from its imprint again**, once it hung across what
/// goes and what stays, whichever of the two it is of.
#[test]
fn a_part_of_a_laid_imprint_does_not_hang_across_two_zones() {
    let [before, after] = before_and_after();
    for goes in [false, true] {
        let mut game = Game::start(&before);
        let boss = hurt(&mut game);
        let rack = lay_a_rack(&mut game, CELLAR);
        let shelf = called(&game, "Shelf");
        let floor = the(&game, within(CELLAR, id(1)));
        if goes {
            assert!(game.world.set_parent(rack, Some(boss)));
        }
        let onto = if goes { floor } else { boss };
        assert!(game.world.set_parent(shelf, Some(onto)));
        let [shelf, rack] = [shelf, rack].map(|one| game.world.persistent_id(one));

        let (shelf, rack) = (shelf.expect("it lives"), rack.expect("it lives"));
        assert_untied(&game.save(), &after, shelf, rack);
    }
}

/// **A part taken off an imprint carried elsewhere is where it was left**, moved with its level and
/// named still: it is not where the imprint is too, and the game loads.
#[test]
fn a_part_taken_off_an_imprint_carried_elsewhere_is_named_still() {
    let files = Files::new().with_a_rack_in(level_of(CELLAR));
    let root = files.levels[&asset(level_of(CELLAR))].imprints[0].root;
    let mut after = files.clone();
    let [cellar, attic] = [CELLAR, ATTIC].map(|n| asset(level_of(n)));
    let level = after.levels.get_mut(&cellar).expect("a level");
    let rack = level.imprints.remove(0);
    level.entities.retain(|one| *one != root);
    let level = after.levels.get_mut(&attic).expect("a level");
    level.entities.push(root);
    level.imprints.push(rack);
    let up = moved("upstairs", root, level_of(CELLAR), level_of(ATTIC));
    let mut game = Game::start(&files);
    game.open(3);
    let [rack, shelf] = ["Rack", "Shelf"].map(|name| called(&game, name));
    assert!(game.world.set_parent(shelf, None));
    assert!(game.world.move_to_zone(rack, Some(zone(3))));
    watch(&mut game, shelf);
    game.leave(3);
    let save = game.save();
    let without = Game::load(&save, &files, &[]);
    assert_watched(&without, "Shelf", "no directive");

    let mut game = Game::load(&save, &saying(&after, &[up]), &[]);
    game.open(3);

    assert_eq!(unmet(&game), []);
    for (name, n) in [("Shelf", ATTIC), ("Rack", 3)] {
        let one = called(&game, name);
        assert_eq!(game.world.zone_of(one), Some(zone(n)), "{name}");
    }
    assert_watched(&game, "Shelf", "moved");
}
