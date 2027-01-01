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

//! An entity that cannot be moved between levels: the load says why, and is the one it would be
//! had the studio said nothing.

use super::moved::{
    assert_upstairs, before_and_after, hurt, to_the_attic, with_a_boss, without_the_boss, ATTIC,
    CELLAR,
};
use super::*;
use crate::ecs::{BodyMotion, Traveller};
use crate::scene::sheet::tests::assert_same_world;

/// What the player did to one before the save.
type Deed = fn(&mut World, EntityId);

/// Returns the motion of each body of `game`, none for one its level brings for the first time.
fn motions(game: &Game) -> BTreeMap<Option<PersistentId>, Option<BodyMotion>> {
    let bodies = game.world.iter_entities();
    let bodies = bodies.filter(|one| game.world.get::<RigidBody>(*one).is_some());
    let motions = bodies.map(|one| {
        let motion = game.world.get::<BodyMotion>(one);
        (game.world.persistent_id(one), motion.copied())
    });
    motions.collect()
}

/// Fails unless `directive`, called `upstairs`, changes nothing of the load of `save` over
/// `files`, is said not to be met, once, and is not noted by the next save.
#[track_caller]
fn assert_unmet(save: &SceneFile, files: &Files, directive: String, what: &str) {
    let mut expected = Game::load(save, files, &[]);

    let mut game = Game::load(save, &saying(files, &[directive]), &[]);

    let told = unmet(&game);
    assert_eq!(told.len(), 1, "{what}: {told:?}");
    assert_eq!(told[0].0, "upstairs", "{what}");
    assert!(!told[0].1.is_empty(), "{what}: no reason");
    assert_eq!(directed(&game, "upstairs"), [], "{what}");
    let is_other = |entry: &&ReportEntry| !matches!(entry.kind, ReportKind::DirectiveUnmet { .. });
    let others: Vec<_> = game.said.iter().filter(is_other).cloned().collect();
    assert_eq!(others, expected.said, "{what}");
    assert_eq!(motions(&game), motions(&expected), "{what}");
    for one in [&mut expected, &mut game] {
        one.open(3);
    }
    let worlds = [&expected, &game].map(|one| capture_world(&one.world).expect("captures"));
    assert_same_world(&worlds[0], &worlds[1]);
    assert_eq!(noted(&game.save()), [""; 0], "{what}");
}

/// **It is not known which of several zones is meant**: that of the level it leaves, or of the one
/// it goes to.
#[test]
fn one_among_several_zones_of_a_level_is_not_moved() {
    let [before, after] = before_and_after();
    for (what, twice) in [("two of the cellar", CELLAR), ("two of the attic", ATTIC)] {
        let mut game = Game::start(&before);
        game.open_as(zone(4), level_of(twice));
        hurt(&mut game);
        let save = game.save();

        assert_unmet(&save, &after, to_the_attic(), what);
    }
}

/// **An entity its new level does not hold today is not moved**, nor one moved to a level nobody
/// has.
#[test]
fn one_its_new_level_does_not_hold_is_not_moved() {
    let [before, _] = before_and_after();
    let mut game = Game::start(&before);
    hurt(&mut game);
    let save = game.save();
    let gone = without_the_boss(&before, CELLAR);
    let nowhere = moved(
        "upstairs",
        id(super::moved::BOSS),
        level_of(CELLAR),
        "levels/moon.kscene",
    );

    assert_unmet(&save, &gone, to_the_attic(), "the attic lacks it");
    assert_unmet(&save, &before, to_the_attic(), "it never left");
    assert_unmet(&save, &gone, nowhere, "no such level");
}

/// **An entity the player changed in its new level already is not moved over what he did there.**
#[test]
fn one_changed_in_both_levels_is_not_moved() {
    let before = with_a_boss(&Files::new(), CELLAR, 8.0, "Boss");
    let before = with_a_boss(&before, ATTIC, 40.0, "Attic boss");
    let after = without_the_boss(&before, CELLAR);
    let deeds: [(&str, Deed); 2] = [
        ("changed", |world, boss| {
            assert!(world.set_component(boss, placed(5.0)));
        }),
        ("killed", |world, boss| assert!(world.despawn(boss))),
    ];
    for (what, deed) in deeds {
        let mut game = Game::start(&before);
        hurt(&mut game);
        let boss = called(&game, "Attic boss");
        deed(&mut game.world, boss);
        let save = game.save();

        assert_unmet(&save, &after, to_the_attic(), what);
    }
}

/// **One that cannot be moved is moved by the first load that can**: its new level holds it by
/// then.
#[test]
fn one_not_moved_yet_is_moved_by_a_later_load() {
    let [before, after] = before_and_after();
    let mut game = Game::start(&before);
    hurt(&mut game);
    let first = Game::load(&game.save(), &saying(&before, &[to_the_attic()]), &[]);
    let known = the(&first, within(CELLAR, id(super::moved::BOSS)));
    assert_eq!(state(&first, known), (PLAYED.0, PLAYED.1, "Boss"));
    assert_eq!(unmet(&first).len(), 1);
    let mut first = first;
    let save = first.save();

    let mut game = Game::load(&save, &saying(&after, &[to_the_attic()]), &[]);

    assert_eq!(unmet(&game), []);
    assert_upstairs(&game);
    assert_eq!(noted(&game.save()), ["upstairs"]);
}

/// **A traveller is not moved to a zone that is left**: it would fall asleep there. Its level never
/// made it one, the player did.
#[test]
fn a_traveller_is_not_moved_to_a_zone_left() {
    let [before, after] = before_and_after();
    for is_hat in [false, true] {
        let mut game = Game::start(&before);
        let boss = hurt(&mut game);
        let one = match is_hat {
            false => boss,
            true => {
                game.world.set_active_zone(Some(zone(CELLAR)));
                let hat = game.world.spawn((placed(0.5), Name::new("Hat")));
                game.world.set_active_zone(None);
                assert!(game.world.set_parent(hat, Some(boss)));
                hat
            }
        };
        let name = "with the player".to_owned();
        let known = game.world.add_component(one, Traveller { name });
        known.expect("it was none");
        game.leave(ATTIC);
        let save = game.save();

        assert_unmet(&save, &after, to_the_attic(), &format!("a hat: {is_hat}"));
    }
}
