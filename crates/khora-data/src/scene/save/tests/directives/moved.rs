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

//! An entity that lives in another level since: what the player made of it is found there, over
//! what that level says of it.

use super::*;
use crate::ecs::{Member, Transform};

/// The entity that goes from one level to another.
pub(super) const BOSS: u64 = 7;

/// The level the boss was of, that of zone 1.
pub(super) const CELLAR: u64 = 1;

/// The level it is of since, that of zone 2.
pub(super) const ATTIC: u64 = 2;

/// Returns `files`, a boss in the level of zone `n`, of that mass and called `name`, at 30.
pub(super) fn with_a_boss(files: &Files, n: u64, mass: f32, name: &str) -> Files {
    files.editing(level_of(n), |world| {
        let boss = put(world, BOSS, name, 30.0);
        let body = RigidBody { mass, ..body() };
        world.add_component(boss, body).expect("it had none");
    })
}

/// Returns `files`, without the boss in the level of zone `n`.
pub(super) fn without_the_boss(files: &Files, n: u64) -> Files {
    files.editing(level_of(n), |world| {
        let boss = at(world, BOSS);
        assert!(world.despawn(boss));
    })
}

/// Returns files with a boss in the cellar, and the same once it lives in the attic.
pub(super) fn before_and_after() -> [Files; 2] {
    let before = with_a_boss(&Files::new(), CELLAR, 8.0, "Boss");
    let after = with_a_boss(
        &without_the_boss(&before, CELLAR),
        ATTIC,
        40.0,
        "Attic boss",
    );
    [before, after]
}

/// Returns the directive that moves the boss from the cellar to the attic.
pub(super) fn to_the_attic() -> String {
    moved("upstairs", id(BOSS), level_of(CELLAR), level_of(ATTIC))
}

/// Has the player change the mass and the place of the boss of zone 1, not its name.
#[track_caller]
pub(super) fn hurt(game: &mut Game) -> EntityId {
    let boss = the(game, within(CELLAR, id(BOSS)));
    game.world.get_mut::<RigidBody>(boss).expect("a body").mass = PLAYED.0;
    assert!(game.world.set_component(boss, placed(PLAYED.1)));
    boss
}

/// Fails unless the boss of `game` is that of zone 2 alone, as the player left it, called as the
/// attic calls it.
#[track_caller]
pub(super) fn assert_upstairs(game: &Game) {
    let boss = called(game, "Attic boss");
    assert_eq!(game.world.zone_of(boss), Some(zone(ATTIC)));
    let known = game.world.persistent_id(boss);
    assert_eq!(known, Some(within(ATTIC, id(BOSS))));
    assert_eq!(state(game, boss), (PLAYED.0, PLAYED.1, "Attic boss"));
    let former = game.world.entity_with_id(within(CELLAR, id(BOSS)));
    assert_eq!(former, None, "it is twice");
    assert_eq!(all_called(game, "Boss"), []);
}

/// **What the player made of an entity is found in the level it lives in since**, what he did not
/// touch being as that level says.
#[test]
fn what_the_player_made_of_an_entity_is_found_in_its_new_level() {
    let [before, after] = before_and_after();
    let mut game = Game::start(&before);
    hurt(&mut game);
    play(&mut game, within(CELLAR, id(CRATE)));
    let save = game.save();
    let without = Game::load(&save, &after, &[]);
    let untouched = state(&without, called(&without, "Attic boss"));
    assert_eq!(untouched, (40.0, 30.0, "Attic boss"), "no directive");

    let game = Game::load(&save, &saying(&after, &[to_the_attic()]), &[]);

    assert_upstairs(&game);
    let stayed = the(&game, within(CELLAR, id(CRATE)));
    assert_eq!(state(&game, stayed), PLAYED, "the crate beside it");
    assert!(!directed(&game, "upstairs").is_empty());
    assert_eq!(unmet(&game), []);
    let mut said = game.said.iter();
    assert!(!said.any(|entry| entry.kind == ReportKind::RemovedFromScene));
}

/// **One the player killed is dead in the level it lives in since.**
#[test]
fn a_dead_one_is_dead_in_its_new_level() {
    let [before, after] = before_and_after();
    let mut game = Game::start(&before);
    let boss = the(&game, within(CELLAR, id(BOSS)));
    assert!(game.world.despawn(boss));
    let save = game.save();
    let without = Game::load(&save, &after, &[]);
    assert_eq!(all_called(&without, "Attic boss").len(), 1, "no directive");

    let game = Game::load(&save, &saying(&after, &[to_the_attic()]), &[]);

    assert_eq!(all_called(&game, "Attic boss"), []);
    assert_eq!(all_called(&game, "Boss"), []);
    assert_eq!(all_called(&game, "Crate").len(), 3, "everyone else");
}

/// **An imprint goes with all its parts**: what the player made of one is found in the imprint the
/// new level holds.
#[test]
fn an_imprint_goes_with_its_parts() {
    let before = Files::new().with_a_rack_in(level_of(CELLAR));
    let mut after = before.clone();
    let [cellar, attic] = [CELLAR, ATTIC].map(|n| asset(level_of(n)));
    let level = after.levels.get_mut(&cellar).expect("a level");
    let rack = level.imprints.remove(0);
    let root = rack.root;
    level.entities.retain(|one| *one != root);
    let level = after.levels.get_mut(&attic).expect("a level");
    level.entities.push(root);
    level.imprints.push(rack);
    let mut game = Game::start(&before);
    let [rack, shelf] = ["Rack", "Shelf"].map(|name| called(&game, name));
    assert!(game.world.set_component(rack, placed(40.0)));
    assert!(game.world.set_component(shelf, placed(PLAYED.1)));
    let save = game.save();
    let up = moved("upstairs", root, level_of(CELLAR), level_of(ATTIC));

    let game = Game::load(&save, &saying(&after, &[up]), &[]);

    let [rack, shelf] = ["Rack", "Shelf"].map(|name| called(&game, name));
    for (one, x) in [(rack, 40.0), (shelf, PLAYED.1)] {
        assert_eq!(game.world.zone_of(one), Some(zone(ATTIC)));
        let place = game.world.get::<Transform>(one).expect("placed");
        assert_eq!(place.translation.x, x);
    }
    let known = game.world.persistent_id(rack);
    assert_eq!(known, Some(within(ATTIC, root)));
    let member = game.world.get::<Member>(shelf).expect("still a part");
    assert_eq!(member.root, rack);
    assert_eq!(game.world.get::<Parent>(shelf), Some(&Parent(rack)));
}

/// **What the player hung from it goes with it**, and what hangs from that.
#[test]
fn what_the_player_hung_from_it_goes_with_it() {
    let [before, after] = before_and_after();
    let mut game = Game::start(&before);
    let boss = hurt(&mut game);
    game.world.set_active_zone(Some(zone(CELLAR)));
    let [hat, feather] = [("Hat", 0.5), ("Feather", 0.25)]
        .map(|(name, x)| game.world.spawn((placed(x), Name::new(name))));
    assert!(game.world.set_parent(hat, Some(boss)));
    assert!(game.world.set_parent(feather, Some(hat)));
    let save = game.save();

    let game = Game::load(&save, &saying(&after, &[to_the_attic()]), &[]);

    assert_upstairs(&game);
    let [boss, hat, feather] = ["Attic boss", "Hat", "Feather"].map(|name| called(&game, name));
    for (one, above, x) in [(hat, boss, 0.5), (feather, hat, 0.25)] {
        assert_eq!(game.world.get::<Parent>(one), Some(&Parent(above)));
        assert_eq!(game.world.zone_of(one), Some(zone(ATTIC)));
        let place = game.world.get::<Transform>(one).expect("placed");
        assert_eq!(place.translation.x, x);
    }
}

/// **It hangs where its new level hangs it**, among those that level puts beside it, wherever the
/// player had hung it.
#[test]
fn it_takes_the_place_its_new_level_gives_it() {
    let [before, after] = before_and_after();
    let after = after.editing(level_of(ATTIC), |world| {
        let throne = put(world, 8, "Throne", 0.0);
        let guards = [(9, "Guard"), (10, "Page")].map(|(n, name)| put(world, n, name, 0.0));
        for one in [guards[0], at(world, BOSS), guards[1]] {
            assert!(world.set_parent(one, Some(throne)));
        }
    });
    let mut game = Game::start(&before);
    let boss = hurt(&mut game);
    let floor = the(&game, within(CELLAR, id(1)));
    assert!(game.world.set_parent(boss, Some(floor)));
    let save = game.save();

    let game = Game::load(&save, &saying(&after, &[to_the_attic()]), &[]);

    let throne = called(&game, "Throne");
    let held = game.world.get::<Children>(throne).expect("it holds them");
    let names = held.0.iter().map(|one| game.world.get::<Name>(*one));
    let names: Vec<_> = names.map(|name| name.expect("called").as_str()).collect();
    assert_eq!(names, ["Guard", "Attic boss", "Page"]);
    let boss = called(&game, "Attic boss");
    assert_eq!(game.world.get::<Parent>(boss), Some(&Parent(throne)));
    assert_eq!(state(&game, boss).0, PLAYED.0);
}

/// **No one hangs from another zone's**: a part of it the player hung from what stays behind is in
/// the zone of what it hangs from, if of anything.
#[test]
fn a_part_hung_from_what_stays_is_in_the_zone_of_its_parent() {
    let horned = |files: &Files, n| {
        files.editing(level_of(n), |world| {
            let boss = at(world, BOSS);
            let horn = put(world, 8, "Horn", 1.0);
            assert!(world.set_parent(horn, Some(boss)));
        })
    };
    let [before, after] = before_and_after();
    let (before, after) = (horned(&before, CELLAR), horned(&after, ATTIC));
    let mut game = Game::start(&before);
    hurt(&mut game);
    let horn = called(&game, "Horn");
    let floor = the(&game, within(CELLAR, id(1)));
    assert!(game.world.set_parent(horn, Some(floor)));
    let save = game.save();

    let game = Game::load(&save, &saying(&after, &[to_the_attic()]), &[]);

    let horn = called(&game, "Horn");
    if let Some(Parent(above)) = game.world.get::<Parent>(horn) {
        let zones = [horn, *above].map(|one| game.world.zone_of(one));
        assert_eq!(zones[0], zones[1], "its zone, and that of its parent");
    }
}

/// Returns the files of [`before_and_after`], the crate of the cellar hung from its floor, and a
/// horn from the boss.
fn tied() -> [Files; 2] {
    let [before, after] = before_and_after();
    let hung = |files: &Files| {
        files.editing(level_of(CELLAR), |world| {
            let (stays, floor) = (at(world, CRATE), at(world, 1));
            assert!(world.set_parent(stays, Some(floor)));
        })
    };
    let horned = |files: &Files, n| {
        files.editing(level_of(n), |world| {
            let boss = at(world, BOSS);
            let horn = put(world, 8, "Horn", 1.0);
            assert!(world.set_parent(horn, Some(boss)));
        })
    };
    [horned(&hung(&before), CELLAR), horned(&hung(&after), ATTIC)]
}

/// Fails unless the one known as `known` hangs from the one known as `above`, in one zone with it,
/// once `save` is loaded over `files`, then saved and loaded again; and unless the load says only
/// that of it.
#[track_caller]
pub(super) fn assert_untied(
    save: &SceneFile,
    files: &Files,
    known: PersistentId,
    above: PersistentId,
) {
    let mut game = Game::load(save, &saying(files, &[to_the_attic()]), &[]);

    assert_eq!(unmet(&game), []);
    let told = directed(&game, "upstairs");
    let ties: Vec<_> = told.iter().filter(|told| told.1 == "Parent").collect();
    assert_eq!(ties, [&(Some(known), "Parent", "")]);
    let is_other = |entry: &&ReportEntry| {
        let is_its = entry.entity == Some(known) || entry.kind == ReportKind::RemovedFromScene;
        is_its && !matches!(entry.kind, ReportKind::Directed { .. })
    };
    assert_eq!(game.said.iter().find(is_other), None);
    let again = Game::load(&game.save(), files, &[]);
    for game in [game, again] {
        let (one, above) = (the(&game, known), the(&game, above));
        assert_eq!(game.world.get::<Parent>(one), Some(&Parent(above)));
        assert_eq!(game.world.zone_of(one), game.world.zone_of(above));
    }
}

/// **An entity that stays hangs no more from the one that goes**: it is where its level has it, and
/// the report says so.
#[test]
fn one_that_stays_hangs_no_more_from_the_one_that_goes() {
    let [before, after] = tied();
    let mut game = Game::start(&before);
    let boss = hurt(&mut game);
    let known = within(CELLAR, id(CRATE));
    let stays = the(&game, known);
    assert!(game.world.set_parent(stays, Some(boss)));

    assert_untied(&game.save(), &after, known, within(CELLAR, id(1)));
}

/// **A part of the one that goes hangs no more from what stays**: it is where the new level hangs
/// it, and the report says so.
#[test]
fn a_part_that_goes_hangs_no_more_from_what_stays() {
    let [before, after] = tied();
    let mut game = Game::start(&before);
    hurt(&mut game);
    let (horn, floor) = (called(&game, "Horn"), the(&game, within(CELLAR, id(1))));
    assert!(game.world.set_parent(horn, Some(floor)));

    let known = within(ATTIC, id(8));
    assert_untied(&game.save(), &after, known, within(ATTIC, id(BOSS)));
}

/// **A tie is undone though the save says nothing else of the one that goes**: the player only hung
/// something across the two.
#[test]
fn a_tie_is_undone_when_it_is_all_the_save_says() {
    let [before, after] = tied();
    let [stays, floor, boss, horn] = [CRATE, 1, BOSS, 8].map(|n| within(CELLAR, id(n)));
    let ties = [
        ((stays, boss), (stays, floor)),
        (
            (horn, floor),
            (within(ATTIC, id(8)), within(ATTIC, id(BOSS))),
        ),
    ];
    for ((one, onto), (known, above)) in ties {
        // No body fell asleep yet: a motion would be something else to say.
        let mut game = Game::in_the_house(&before);
        [CELLAR, ATTIC].iter().for_each(|n| game.open(*n));
        let [one, onto] = [one, onto].map(|known| the(&game, known));
        assert!(game.world.set_parent(one, Some(onto)));

        assert_untied(&game.save(), &after, known, above);
    }
}

/// **One the player only hung from what stays goes without that tie**, and nothing of it is told
/// lost.
#[test]
fn one_only_hung_from_what_stays_goes_without_the_tie() {
    let [before, after] = before_and_after();
    let mut game = Game::in_the_house(&before);
    [CELLAR, ATTIC].iter().for_each(|n| game.open(*n));
    let [boss, stays] = [BOSS, CRATE].map(|n| the(&game, within(CELLAR, id(n))));
    assert!(game.world.set_parent(boss, Some(stays)));

    let game = Game::load(&game.save(), &saying(&after, &[to_the_attic()]), &[]);

    assert_eq!(unmet(&game), []);
    let mut said = game.said.iter();
    assert!(!said.any(|entry| entry.kind == ReportKind::RemovedFromScene));
    let boss = called(&game, "Attic boss");
    assert_eq!(state(&game, boss), (40.0, 30.0, "Attic boss"));
    assert_eq!(game.world.get::<Parent>(boss), None);
}
