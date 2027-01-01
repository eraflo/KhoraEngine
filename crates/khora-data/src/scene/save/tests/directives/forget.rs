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

//! A value the studio takes back: the level's own of today stands, whatever the player made of
//! it, and all else the player made stays.

use khora_core::renderer::light::{LightType, PointLight};

use super::*;
use crate::ecs::Light;

/// Returns the save of a game whose player changed the crate of zone 1, and the files since: that
/// crate is heavier.
fn played() -> (SceneFile, Files) {
    let files = Files::new();
    let save = played_in(&files, &[1]).save();
    (save, heavier(&files, level_of(1)))
}

/// **A value forgotten is the level's again**, today's, and what else the player made of the
/// entity stays.
#[test]
fn a_value_forgotten_is_the_levels_again() {
    let (save, files) = played();
    let known = within(1, id(CRATE));
    let without = Game::load(&save, &files, &[]);
    assert_eq!(
        state(&without, the(&without, known)),
        PLAYED,
        "no directive"
    );
    let lighter = forget("lighter", level_of(1), id(CRATE), "RigidBody", MASS);

    let game = Game::load(&save, &saying(&files, &[lighter]), &[]);

    let (_, x, name) = PLAYED;
    assert_eq!(state(&game, the(&game, known)), (PATCHED, x, name));
    let expected = [(Some(known), "RigidBody", "mass")];
    assert_eq!(directed(&game, "lighter"), expected);
    assert_eq!(unmet(&game), []);
}

/// **A value of a level that did not change is forgotten too.**
#[test]
fn a_value_is_forgotten_over_a_level_that_did_not_change() {
    let files = Files::new();
    let save = played_in(&files, &[1]).save();
    let lighter = forget("lighter", level_of(1), id(CRATE), "RigidBody", MASS);

    let game = Game::load(&save, &saying(&files, &[lighter]), &[]);

    let (_, x, name) = PLAYED;
    let one = the(&game, within(1, id(CRATE)));
    assert_eq!(state(&game, one), (body().mass, x, name));
}

/// **An entity is named by the id a report gives too**: the one it has in its zone.
#[test]
fn an_entity_is_named_by_the_id_of_a_report() {
    let (save, files) = played();
    let known = within(1, id(CRATE));
    let lighter = forget("lighter", level_of(1), known, "RigidBody", MASS);

    let game = Game::load(&save, &saying(&files, &[lighter]), &[]);

    assert_eq!(state(&game, the(&game, known)).0, PATCHED);
    assert_eq!(unmet(&game), []);
}

/// Returns a lamp that shines so bright, so far.
fn lamp(intensity: f32, range: f32) -> Light {
    Light::new(LightType::Point(PointLight {
        intensity,
        range,
        ..PointLight::default()
    }))
}

/// Returns how bright and how far the lamp of `one` shines, and whether it is lit.
#[track_caller]
fn shine(game: &Game, one: EntityId) -> (f32, f32, bool) {
    let light = game.world.get::<Light>(one).expect("it has a lamp");
    let LightType::Point(point) = &light.light_type else {
        panic!("not a lamp: {light:?}");
    };
    (point.intensity, point.range, light.enabled)
}

/// **A path that names a group of values forgets all of them**, and those beside it stay; one
/// that names a single value of it, that one alone.
#[test]
fn a_path_forgets_all_the_values_under_it() {
    let lit = |lamp: Light| {
        Files::new().editing(level_of(1), |world| {
            let one = at(world, CRATE);
            world.add_component(one, lamp).expect("it had none");
        })
    };
    let mut game = Game::start(&lit(lamp(100.0, 10.0)));
    let known = within(1, id(CRATE));
    let put_out = Light {
        enabled: false,
        ..lamp(200.0, 20.0)
    };
    let one = the(&game, known);
    assert!(game.world.set_component(one, put_out));
    let save = game.save();
    let files = lit(lamp(300.0, 30.0));
    let cases = [
        (None, (200.0, 20.0, false)),
        (Some("light_type.Point.range"), (200.0, 30.0, false)),
        (Some("light_type.Point"), (300.0, 30.0, false)),
        (Some("light_type"), (300.0, 30.0, false)),
    ];
    for (path, expected) in cases {
        let directives =
            path.map(|path| forget("lamp", level_of(1), id(CRATE), "Light", Some(path)));
        let directives: Vec<String> = directives.into_iter().collect();

        let game = Game::load(&save, &saying(&files, &directives), &[]);

        assert_eq!(shine(&game, the(&game, known)), expected, "{path:?}");
        let told = directed(&game, "lamp");
        assert_eq!(told.is_empty(), path.is_none(), "{path:?}: {told:?}");
        for (whom, component, at) in told {
            assert_eq!((whom, component), (Some(known), "Light"), "{path:?}");
            assert!(at.starts_with(path.unwrap_or_default()), "{path:?}: {at}");
        }
    }
}

/// What a player does of the components of an entity.
type Deed = fn(&mut World, EntityId);

/// **A whole component is forgotten when no path is given**: changed, or taken off, it is the
/// level's again.
#[test]
fn a_whole_component_changed_or_taken_off_is_the_levels_again() {
    let deeds: [(&str, Deed); 2] = [
        ("changed", |world, one| {
            let mut body = world.get_mut::<RigidBody>(one).expect("a body");
            body.mass = 3.0;
            body.ccd_enabled = true;
        }),
        ("taken off", |world, one| {
            world
                .remove_component::<RigidBody>(one)
                .expect("it had one");
        }),
    ];
    let files = Files::new();
    let known = within(1, id(CRATE));
    let bare = forget("bare", level_of(1), id(CRATE), "RigidBody", None);
    for (what, deed) in deeds {
        let mut game = Game::start(&files);
        let one = the(&game, known);
        assert!(game.world.set_component(one, Name::new("Mine")));
        deed(&mut game.world, one);
        let save = game.save();
        let today = heavier(&files, level_of(1));
        let without = Game::load(&save, &today, &[]);
        let body = without.world.get::<RigidBody>(the(&without, known));
        assert_ne!(
            body.map(|body| body.mass),
            Some(PATCHED),
            "{what}, no directive"
        );

        let game = Game::load(&save, &saying(&today, std::slice::from_ref(&bare)), &[]);

        let one = the(&game, known);
        let body = game.world.get::<RigidBody>(one).expect("the level's");
        assert_eq!((body.mass, body.ccd_enabled), (PATCHED, false), "{what}");
        assert_eq!(game.world.get(one), Some(&Name::new("Mine")), "{what}");
        assert!(!directed(&game, "bare").is_empty(), "{what}");
    }
}

/// **A component the player put on is forgotten whole**: the entity has it no more, and keeps the
/// others.
#[test]
fn a_component_put_on_is_taken_off() {
    let files = Files::new();
    let known = within(1, id(CRATE));
    let mut game = Game::start(&files);
    play(&mut game, known);
    let one = the(&game, known);
    let added = game.world.add_component(one, lamp(1.0, 1.0));
    added.expect("it had none");
    let save = game.save();
    let without = Game::load(&save, &files, &[]);
    let has_a_lamp = |game: &Game| game.world.get::<Light>(the(game, known)).is_some();
    assert!(has_a_lamp(&without), "no directive");
    let dark = forget("dark", level_of(1), id(CRATE), "Light", None);

    let game = Game::load(&save, &saying(&files, &[dark]), &[]);

    assert!(!has_a_lamp(&game));
    assert_eq!(state(&game, the(&game, known)), PLAYED);
    let whom: Vec<_> = directed(&game, "dark").iter().map(|told| told.0).collect();
    assert_eq!(whom, [Some(known)]);
}

/// **A part of an imprint is forgotten by the id it has once its stamp is expanded.**
#[test]
fn a_part_of_an_imprint_is_forgotten_by_its_expanded_id() {
    let files = Files::new().with_a_rack_in(level_of(1));
    let level = opened(&expand(&files.levels[&asset(level_of(1))], &files).expect("expands"));
    let is_shelf = |one: &EntityId| level.get::<Name>(*one) == Some(&Name::new("Shelf"));
    let shelf = level.iter_entities().find(is_shelf);
    let shelf = level.persistent_id(shelf.expect("a shelf")).expect("known");
    let mut game = Game::start(&files);
    let one = called(&game, "Shelf");
    assert!(game.world.set_component(one, placed(50.0)));
    assert!(game.world.set_component(one, Name::new("Mine")));
    let known = game.world.persistent_id(one);
    let save = game.save();
    let today = files.editing(SHELF, |world| {
        let one = at(world, 1);
        assert!(world.set_component(one, placed(7.0)));
    });
    let x = |game: &Game| {
        let place = game.world.get::<Transform>(called(game, "Mine"));
        place.expect("placed").translation.x
    };
    assert_eq!(x(&Game::load(&save, &today, &[])), 50.0, "no directive");
    let back = forget("back", level_of(1), shelf, "Transform", Some("translation"));

    let game = Game::load(&save, &saying(&today, &[back]), &[]);

    assert_eq!(x(&game), 7.0);
    let expected = [(known, "Transform", "translation")];
    assert_eq!(directed(&game, "back"), expected);
}
