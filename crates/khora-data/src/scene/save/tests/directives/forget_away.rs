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

//! A value forgotten of one that left its level: it is that level's still, wherever it went.

use khora_macros::Component;
use serde::{Deserialize, Serialize};

use super::*;
use crate::ecs::Traveller;

/// Returns the state of the entity known as `known` once `save` is loaded over `files`, zone 3
/// opened, with the zone it is in.
#[track_caller]
fn found(
    save: &SceneFile,
    files: &Files,
    known: PersistentId,
) -> (Option<ZoneId>, f32, f32, String) {
    let mut game = Game::load(save, files, &[]);
    game.open(3);
    let one = the(&game, known);
    let (mass, x, name) = state(&game, one);
    (game.world.zone_of(one), mass, x, name.to_owned())
}

/// **One carried out of its level for good takes that level's value back**, today's, in the game,
/// in another zone, and in one left with it.
#[test]
fn one_carried_elsewhere_takes_its_levels_value_back() {
    let files = Files::new();
    let known = within(1, id(CRATE));
    let lighter = forget("lighter", level_of(1), id(CRATE), "RigidBody", MASS);
    for to in [0, 2, 3] {
        let place = (to > 0).then(|| zone(to));
        let mut game = Game::start(&files);
        game.open(3);
        play(&mut game, known);
        let one = the(&game, known);
        assert!(game.world.move_to_zone(one, place));
        game.leave(3);
        let save = game.save();
        let (played, x, name) = PLAYED;
        for (today, mass) in [
            (files.clone(), body().mass),
            (heavier(&files, level_of(1)), PATCHED),
        ] {
            let without = found(&save, &today, known);
            assert_eq!(without, (place, played, x, name.to_owned()), "no directive");

            let with = found(
                &save,
                &saying(&today, std::slice::from_ref(&lighter)),
                known,
            );

            assert_eq!(with, (place, mass, x, name.to_owned()), "in place {to}");
        }
    }
}

/// **A traveller takes back the value of the level that brought it**, its zone open or left.
#[test]
fn a_traveller_takes_the_value_of_the_level_that_brought_it() {
    let files = Files::new().editing(level_of(1), |world| {
        let one = at(world, CRATE);
        let name = "chest".to_owned();
        let known = world.add_component(one, Traveller { name });
        known.expect("it was none");
    });
    let known = PersistentId::named("traveller:chest");
    let lighter = forget("lighter", level_of(1), id(CRATE), "RigidBody", MASS);
    let today = heavier(&files, level_of(1));
    for is_left in [false, true] {
        let mut game = Game::start(&files);
        play(&mut game, known);
        if is_left {
            game.leave(1);
        }
        let save = game.save();
        let (played, x, name) = PLAYED;
        let without = found(&save, &today, known);
        assert_eq!(without, (None, played, x, name.to_owned()), "no directive");

        let with = found(
            &save,
            &saying(&today, std::slice::from_ref(&lighter)),
            known,
        );

        let expected = (None, PATCHED, x, name.to_owned());
        assert_eq!(with, expected, "its zone left: {is_left}");
    }
}

/// What a creature is shaped like.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
enum SaveShape {
    #[default]
    Shapeless,
    Ball {
        size: f32,
        weight: f32,
    },
}

/// What the crate is made into.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Spatial)]
struct SaveMould {
    shape: SaveShape,
}

/// Returns the mould of a ball of that size, as heavy as it is large.
fn ball(size: f32) -> SaveMould {
    let shape = SaveShape::Ball { size, weight: size };
    SaveMould { shape }
}

/// **A path that names a variant forgets all it holds**, of one that left its level as of one that
/// stayed.
#[test]
fn a_path_to_a_variant_forgets_all_it_holds_wherever_it_is() {
    let moulded = |size| {
        Files::new().editing(level_of(1), |world| {
            let one = at(world, CRATE);
            world.add_component(one, ball(size)).expect("it had none");
        })
    };
    let known = within(1, id(CRATE));
    let path = Some("shape.Ball");
    let smaller = forget("smaller", level_of(1), id(CRATE), "SaveMould", path);
    for is_carried in [false, true] {
        let mut game = Game::start(&moulded(10.0));
        let one = the(&game, known);
        assert!(game.world.set_component(one, ball(90.0)));
        if is_carried {
            assert!(game.world.move_to_zone(one, None));
        }
        let today = saying(&moulded(20.0), std::slice::from_ref(&smaller));

        let game = Game::load(&game.save(), &today, &[]);

        let found = game.world.get::<SaveMould>(the(&game, known));
        assert_eq!(found, Some(&ball(20.0)), "carried: {is_carried}");
    }
}

/// **A path inside a value held whole cannot be forgotten**, of one that left its level as of one
/// that stayed: a part of a place is not told from the rest.
#[test]
fn a_part_of_a_value_held_whole_is_not_forgotten_wherever_it_is() {
    let files = Files::new();
    let today = files.editing(level_of(1), |world| {
        let one = at(world, CRATE);
        assert!(world.set_component(one, placed(20.0)));
    });
    let known = within(1, id(CRATE));
    let path = Some("translation.x");
    let back = forget("back", level_of(1), id(CRATE), "Transform", path);
    for is_carried in [false, true] {
        let mut game = Game::start(&files);
        let one = the(&game, known);
        let place = Transform::from_translation(Vec3::new(50.0, 7.0, 0.0));
        assert!(game.world.set_component(one, place));
        if is_carried {
            assert!(game.world.move_to_zone(one, None));
        }
        let today = saying(&today, std::slice::from_ref(&back));

        let game = Game::load(&game.save(), &today, &[]);

        let found = game.world.get::<Transform>(the(&game, known));
        let found = found.expect("placed").translation;
        assert_eq!(found, place.translation, "carried: {is_carried}");
        assert_eq!(unmet(&game).len(), 1, "carried: {is_carried}");
    }
}
