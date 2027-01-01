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

//! What a directive names of a component: as this build does or once did, and nothing else.

use khora_macros::Component;
use serde::{Deserialize, Serialize};

use super::*;

/// How a cloak is lined.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
struct SaveLining {
    warm: f32,
    #[serde(default)]
    thick: f32,
}

/// What a creature wears; it was a cape, and its lining a fur.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Spatial, formerly = "SaveCape")]
struct SaveCloak {
    length: f32,
    #[component(formerly = "fur")]
    lining: SaveLining,
    pin: Option<SaveLining>,
}

/// Returns a cloak with every value at `at`, and no pin.
fn cloak(at: f32) -> SaveCloak {
    let lining = SaveLining {
        warm: at,
        thick: at,
    };
    SaveCloak {
        length: at,
        lining,
        pin: None,
    }
}

/// Returns files whose crate of zone 1 has a cloak of values at `at`.
fn cloaked(at: f32) -> Files {
    Files::new().editing(level_of(1), |world| {
        let one = at_crate(world);
        world.add_component(one, cloak(at)).expect("it had none");
    })
}

/// Returns the crate of the level `world` holds.
fn at_crate(world: &World) -> EntityId {
    at(world, CRATE)
}

/// Returns the directive that forgets `path` of the `component` of the crate of zone 1.
fn off(component: &str, path: Option<&str>) -> String {
    forget("named", level_of(1), id(CRATE), component, path)
}

/// Returns the directive by which `path` of `component` starts at 50.
fn on(component: &str, path: &str) -> String {
    format!("Default(name: \"named\", component: \"{component}\", path: \"{path}\", value: 50)")
}

/// Returns the save of a game whose player changed all the cloak of the crate of zone 1.
fn worn(is_carried: bool) -> SceneFile {
    let mut game = Game::start(&cloaked(10.0));
    let one = the(&game, within(1, id(CRATE)));
    assert!(game.world.set_component(one, cloak(90.0)));
    if is_carried {
        assert!(game.world.move_to_zone(one, None));
    }
    game.save()
}

/// **A name no component or no field of this build has is said**, the directive changing nothing
/// and noted by no save: a slip of the pen shows.
#[test]
fn a_name_this_build_does_not_have_is_said() {
    let save = worn(false);
    let wrong = [
        off("SaveCloaks", None),
        off("SaveCloaks", Some("length")),
        off("SaveCloak", Some("lenght")),
        off("SaveCloak", Some("lining.cold")),
        off("SaveCloak", Some("length.warm")),
        off("SaveCape", Some("fur.cold")),
        on("SaveCloaks", "length"),
        on("SaveCloak", "lenght"),
        on("SaveCloak", "lining.cold"),
        on("SaveCloak", "length.warm"),
    ];
    for directive in wrong {
        let mut game = Game::load(
            &save,
            &saying(&cloaked(20.0), std::slice::from_ref(&directive)),
            &[],
        );

        let told = unmet(&game);
        assert_eq!(told.len(), 1, "{directive}: {told:?}");
        assert_eq!(told[0].0, "named", "{directive}");
        let held = game
            .world
            .get::<SaveCloak>(the(&game, within(1, id(CRATE))));
        assert_eq!(held, Some(&cloak(90.0)), "{directive}");
        assert_eq!(directed(&game, "named"), [], "{directive}");
        assert_eq!(noted(&game.save()), [""; 0], "{directive}");
    }
}

/// **A value is forgotten by a former name of its component or its field too**, of one that left its
/// level as of one that stayed; the report calls it as this build does.
#[test]
fn a_value_is_forgotten_by_a_former_name() {
    let known = within(1, id(CRATE));
    for is_carried in [false, true] {
        let save = worn(is_carried);
        for (component, path) in [
            ("SaveCloak", "lining.warm"),
            ("SaveCape", "lining.warm"),
            ("SaveCloak", "fur.warm"),
            ("SaveCape", "fur.warm"),
        ] {
            let what = format!("{component}.{path}, carried: {is_carried}");
            let today = saying(&cloaked(20.0), &[off(component, Some(path))]);

            let game = Game::load(&save, &today, &[]);

            assert_eq!(unmet(&game), [], "{what}");
            let mut expected = cloak(90.0);
            expected.lining.warm = 20.0;
            let held = game.world.get::<SaveCloak>(the(&game, known));
            assert_eq!(held, Some(&expected), "{what}");
            let told = [(Some(known), "SaveCloak", "lining.warm")];
            assert_eq!(directed(&game, "named"), told, "{what}");
        }
    }
}

/// **What an option may hold is not checked**: the type's default holds none, and there is nothing
/// to do.
#[test]
fn a_path_into_an_empty_option_has_nothing_to_do() {
    let save = worn(false);
    for directive in [
        off("SaveCloak", Some("pin.cold")),
        on("SaveCloak", "pin.cold"),
    ] {
        let today = saying(&cloaked(20.0), std::slice::from_ref(&directive));

        let mut game = Game::load(&save, &today, &[]);

        assert_eq!(unmet(&game), [], "{directive}");
        assert_eq!(directed(&game, "named"), [], "{directive}");
        assert_eq!(noted(&game.save()), ["named"], "{directive}");
    }
}
