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

//! Bodies saved asleep over a level that changed since, or that did not.

use khora_core::script::ScriptValue;

use super::*;
use crate::ecs::{
    ComponentProvenance, FieldKind, PackedField, PackedLayout, RuntimeComponentDecl,
    SemanticDomain, SimulatedTransform, Transform,
};

/// **Over the same levels every body stays asleep**: the game's own, those of its zones open,
/// and those of a zone left once it opens.
#[test]
fn bodies_stay_asleep_over_the_same_levels() {
    let files = Files::new();
    let save = Game::start(&files).save();

    let mut game = Game::load(&save, &files, &[]);

    assert_eq!(game.asleep(), ALL_ASLEEP);
    game.open(3);
    assert!(game.is_asleep(3), "the zone left");
}

/// **One level changed wakes every body that loads**, whichever place is over it: one may rest
/// on what another place holds.
#[test]
fn one_level_changed_wakes_the_bodies_of_every_place() {
    let files = Files::new();
    let save = Game::start(&files).save();
    for path in [HOUSE, level_of(1), level_of(2)] {
        let game = Game::load(&save, &files.renaming(path, 1), &[]);

        assert_eq!(game.asleep(), ALL_AWAKE, "{path} changed");
    }
}

/// **The level of a zone left wakes no one until that zone opens**: its own bodies wake then,
/// those around it sleep on.
#[test]
fn the_level_of_a_zone_left_wakes_its_own_bodies_alone() {
    let files = Files::new();
    let save = Game::start(&files).save();

    let mut game = Game::load(&save, &files.renaming(level_of(3), 1), &[]);

    assert_eq!(game.asleep(), ALL_ASLEEP);
    game.open(3);
    assert!(!game.is_asleep(3), "the bodies of the zone left are asleep");
    assert_eq!(game.asleep(), ALL_ASLEEP, "those around it");
}

/// **A zone left whose bodies stay asleep is judged by its own level**: another one changed
/// does not wake them.
#[test]
fn a_zone_left_sleeps_on_when_another_level_changed() {
    let files = Files::new();
    let save = Game::start(&files).save();

    let mut game = Game::load(&save, &files.renaming(HOUSE, 1), &[]);

    game.open(3);
    assert!(game.is_asleep(3));
}

/// **A game without a level of its own has nothing under it that could change**: its bodies
/// stay asleep, until the level of one of its zones changes.
#[test]
fn bodies_of_a_game_without_a_level_stay_asleep() {
    let mut files = Files::new();
    files.levels.remove(&asset(HOUSE));
    let mut game = Game::start(&files);
    let made = put(&mut game.world, 100, "Made", 5.0);
    game.world.add_component(made, body()).expect("it had none");
    game.settle();
    let save = game.save();

    assert_eq!(Game::load(&save, &files, &[]).asleep(), ALL_ASLEEP);

    let patched = files.renaming(level_of(1), 1);
    assert_eq!(Game::load(&save, &patched, &[]).asleep(), ALL_AWAKE);
}

/// **A body woken is where it was, as fast as it was**: only its sleep is over, and one that
/// had no motion is given none.
#[test]
fn a_body_woken_keeps_its_speed_and_its_pose() {
    let files = Files::new();
    let mut game = Game::start(&files);
    let motion = BodyMotion {
        linear: Vec3::new(0.5, -0.25, 2.0),
        angular: Vec3::new(0.0, 3.0, -1.0),
        asleep: true,
    };
    let pose = SimulatedTransform::from_parts(Vec3::new(7.0, 8.0, 9.0), Default::default());
    for n in [0, 1, 2] {
        let [one] = game.bodies(n)[..] else {
            panic!("one crate in place {n}");
        };
        assert!(game.world.set_component(one, motion));
        game.world.add_component(one, pose).expect("it had none");
    }
    let save = game.save();

    let game = Game::load(&save, &files.renaming(HOUSE, 1), &[]);

    for n in [0, 1, 2] {
        let one = game.bodies(n)[0];
        let held = game.world.get::<BodyMotion>(one).copied();
        let awake = BodyMotion {
            asleep: false,
            ..motion
        };
        assert_eq!(held, Some(awake), "place {n}");
        assert_eq!(game.world.get::<SimulatedTransform>(one), Some(&pose));
        assert_eq!(game.world.get::<Transform>(one), Some(&placed(1.0)));
    }
    let moving = game.world.iter_entities();
    let moving = moving.filter(|one| game.world.get::<BodyMotion>(*one).is_some());
    assert_eq!(moving.count(), 3, "the crates alone have a motion");
}

/// **A game saved again over the level that changed finds its bodies asleep there**: they wake
/// once, not at each load.
#[test]
fn bodies_settled_over_the_new_level_stay_asleep_over_it() {
    let files = Files::new();
    let save = Game::start(&files).save();
    let patched = files.renaming(HOUSE, 1);
    let mut game = Game::load(&save, &patched, &[]);
    assert_eq!(game.asleep(), ALL_AWAKE);
    game.settle();

    let since = game.save();

    assert_eq!(Game::load(&since, &patched, &[]).asleep(), ALL_ASLEEP);
    let former = Game::load(&since, &files, &[]);
    assert_eq!(former.asleep(), ALL_AWAKE, "over the former level");
}

/// **A load prepared again wakes the bodies too**: the world it lands in had its components
/// changed since it was read.
#[test]
fn bodies_wake_when_the_load_is_prepared_again() {
    let files = Files::new();
    let save = Game::start(&files).save();
    let patched = files.renaming(HOUSE, 1);
    let (mut world, house) = (World::new(), patched.house().expect("it has one"));
    let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
    let game = GameToOpen {
        save: &save,
        level: Some((asset(HOUSE), &house)),
        levels: &patched,
        without: &[],
    };
    let read = prepare_save_with(&catalog, hold, game, &patched);
    let (prepared, _, zones) = read.expect("it reads");
    let field = PackedField {
        name: "at".to_owned(),
        kind: FieldKind::Int,
        default: ScriptValue::Int(0),
    };
    let declared = world.register_runtime_component(RuntimeComponentDecl {
        name: "Charge".to_owned(),
        domain: SemanticDomain::Script,
        provenance: ComponentProvenance::Authored,
        resumable: false,
        layout: PackedLayout::new(vec![field]).expect("a valid layout"),
    });
    declared.expect("it registers");

    prepared.commit(&mut world, Identity::Keep);

    let game = Game {
        files: patched,
        house: Some(house),
        world,
        zones,
        said: Vec::new(),
    };
    assert_eq!(game.asleep(), ALL_AWAKE);
}
