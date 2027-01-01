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

//! What a trial says of one save: lost, in conflict, to check, or nothing.

use std::sync::{Arc, LazyLock, RwLock};

use khora_core::ecs::ZoneId;
use khora_core::script::ScriptValue;
use khora_core::sync::RwLockExt;
use khora_data::scene::record::ReportKind;
use khora_data::scene::{SaveFile, SaveSection};
use serde::{Deserialize, Serialize};

use super::{assert_says_nothing, carry, level, open, stand, Game, Today, Version, GOAL};
use super::{HOUSE, TOWN, WOOD};
use crate::prelude::ecs::{Light, LightType, PointLight};
use crate::{
    EngineApp, EngineCore, GameSave, GameWorld, InputEvent, PhaseProvider, Runtime, SceneFile,
    WindowConfig,
};

/// Returns a version whose house holds a tree at `tree`, and nothing else.
fn with_a_tree(tree: f32) -> Version {
    Version::default().with_level(HOUSE, &[(1, "Tree", tree)])
}

/// Returns the save of a game of `version` whose player moved the tree to 10.
fn tree_moved(version: &Version) -> SceneFile {
    let mut game = version.at_home();
    carry(&mut game, "Tree", 10.0);
    version.save(&mut game)
}

/// Fails unless `lines` are one line that names `what`.
#[track_caller]
fn assert_one_naming(lines: &[String], what: &str) {
    let [line] = lines else {
        panic!("one line names `{what}`: {lines:?}");
    };
    assert!(line.contains(what), "{line}");
}

/// **A save that loads clean says nothing**: what the player alone changed is no trouble.
#[test]
fn a_save_that_loads_clean_says_nothing() {
    let version = with_a_tree(1.0);
    let save = tree_moved(&version);
    assert_eq!(version.said(&save), []);

    let tried = Today::pack("trial-clean", &version).says_of(&save);

    assert!(tried.name.starts_with("slot"), "{tried:?}");
    assert_says_nothing(&tried);
}

/// **A field the player changed and the level too is a conflict.**
#[test]
fn a_field_the_player_and_the_level_changed_is_a_conflict() {
    let save = tree_moved(&with_a_tree(1.0));
    let patched = with_a_tree(2.0);
    assert_eq!(patched.said(&save), [ReportKind::BothChanged]);

    let tried = Today::pack("trial-conflict", &patched).says_of(&save);

    assert_one_naming(&tried.conflicts, "translation");
    assert_eq!(
        (tried.refused, tried.lost, tried.to_check),
        Default::default()
    );
}

/// **What the player did to an entity the level lost is lost.**
#[test]
fn what_was_done_to_an_entity_the_level_lost_is_lost() {
    let save = tree_moved(&with_a_tree(1.0));
    let patched = Version::default().with_level(HOUSE, &[(2, "Well", 0.0)]);
    assert_eq!(patched.said(&save), [ReportKind::RemovedFromScene]);

    let tried = Today::pack("trial-lost", &patched).says_of(&save);

    assert_eq!(tried.lost.len(), 1, "{tried:?}");
    let rest = (tried.refused, tried.conflicts, tried.to_check);
    assert_eq!(rest, Default::default());
}

/// **A directive that cannot be applied is to check**, by its name.
#[test]
fn a_directive_that_cannot_be_applied_is_to_check() {
    let version = with_a_tree(1.0);
    let save = tree_moved(&version);
    let saves_ron = Some(
        r#"[Forget(name: "no more halo", level: "levels/house.kscene", entity: 1, component: "Halo")]"#,
    );
    let patched = Version {
        saves_ron,
        ..version
    };
    let said = patched.said(&save);
    assert!(
        matches!(said[..], [ReportKind::DirectiveUnmet { .. }]),
        "{said:?}"
    );

    let tried = Today::pack("trial-unmet", &patched).says_of(&save);

    assert_one_naming(&tried.to_check, "no more halo");
    let rest = (tried.refused, tried.lost, tried.conflicts);
    assert_eq!(rest, Default::default());
}

/// **A directive applied is not said**, and the conflict it settles is none.
#[test]
fn a_directive_applied_is_not_said() {
    let save = tree_moved(&with_a_tree(1.0));
    let saves_ron = Some(
        r#"[Forget(name: "replanted", level: "levels/house.kscene", entity: 1, component: "Transform", path: "translation")]"#,
    );
    let patched = Version {
        saves_ron,
        ..with_a_tree(2.0)
    };
    let said = patched.said(&save);
    assert!(!said.is_empty(), "the directive has something to do");
    let is_its = |kind: &ReportKind| matches!(kind, ReportKind::Directed { .. });
    assert!(said.iter().all(is_its), "{said:?}");

    let tried = Today::pack("trial-directed", &patched).says_of(&save);

    assert_says_nothing(&tried);
}

/// **A value the engine cannot use is to check**, its field named.
#[test]
fn a_value_the_engine_cannot_use_is_to_check() {
    let version = with_a_tree(1.0);
    let mut game = version.at_home();
    let lamp = stand(&mut game, "Lamp", 0.0);
    let light = LightType::Point(PointLight {
        range: 0.0,
        ..PointLight::default()
    });
    game.add_component(lamp, Light::new(light));
    let save = version.save(&mut game);
    let said = version.said(&save);
    assert!(
        matches!(said[..], [ReportKind::Unusable { .. }]),
        "{said:?}"
    );

    let tried = Today::pack("trial-unusable", &version).says_of(&save);

    assert_one_naming(&tried.to_check, "range");
    let rest = (tried.refused, tried.lost, tried.conflicts);
    assert_eq!(rest, Default::default());
}

/// **What is found in a zone left is said**, though the load of the game itself says nothing of it.
#[test]
fn what_is_found_in_a_zone_left_is_said() {
    let old = with_a_tree(1.0).with_level(WOOD, &[(7, "Oak", 1.0)]);
    let mut game = old.at_home();
    open(&mut game, WOOD);
    carry(&mut game, "Oak", 10.0);
    assert!(game.close_zone(ZoneId::of_level(level(WOOD))));
    let save = old.save(&mut game);
    let patched = with_a_tree(1.0).with_level(WOOD, &[(7, "Oak", 2.0)]);
    let loaded = patched
        .world()
        .load_game(&save, level(HOUSE), &patched.house());
    assert!(loaded.expect("the game loads").is_clean());
    assert_eq!(patched.said(&save), [ReportKind::BothChanged]);

    let tried = Today::pack("trial-zone-left", &patched).says_of(&save);

    assert_one_naming(&tried.conflicts, "translation");
    assert_eq!(tried.refused, None);
}

/// **A zone left is opened beside those open**, and both are told of.
#[test]
fn a_zone_left_is_tried_beside_those_open() {
    let old = with_a_tree(1.0)
        .with_level(WOOD, &[(7, "Oak", 1.0)])
        .with_level(TOWN, &[(8, "Well", 1.0)]);
    let mut game = old.at_home();
    open(&mut game, WOOD);
    carry(&mut game, "Oak", 10.0);
    assert!(game.close_zone(ZoneId::of_level(level(WOOD))));
    open(&mut game, TOWN);
    carry(&mut game, "Well", 10.0);
    let save = old.save(&mut game);
    let patched = with_a_tree(1.0)
        .with_level(WOOD, &[(7, "Oak", 2.0)])
        .with_level(TOWN, &[]);
    let said = [ReportKind::RemovedFromScene, ReportKind::BothChanged];
    assert_eq!(patched.said(&save), said, "the town's, then the wood's");

    let tried = Today::pack("trial-zones", &patched).says_of(&save);

    assert_one_naming(&tried.conflicts, "translation");
    assert_eq!(tried.lost.len(), 1, "{tried:?}");
    assert_eq!((tried.refused, tried.to_check), Default::default());
}

/// **A game all in zones is tried over no level.**
#[test]
fn a_game_all_in_zones_is_tried() {
    let old = Version::default().with_level(WOOD, &[(7, "Oak", 1.0)]);
    let mut game = old.world();
    open(&mut game, WOOD);
    carry(&mut game, "Oak", 10.0);
    let patched = Version::default().with_level(WOOD, &[(7, "Oak", 2.0)]);
    let today = Today::pack("trial-no-level", &patched);
    let save = today.folder().join("slot.ksave");
    let ticket = game.file_save_game(GameSave {
        path: save.clone(),
        level: None,
        goal: GOAL,
    });
    let outcome = game.take_save_outcome(ticket).expect("done at the call");
    assert!(outcome.is_ok(), "{outcome:?}");

    let tried = today.answer::<Game>(&save);

    assert_eq!(tried.refused, None);
    assert_one_naming(&tried.conflicts, "translation");
}

/// **Many entities in the same trouble make one line**, which counts the others; another field
/// makes its own.
#[test]
fn many_entities_in_the_same_trouble_make_one_line() {
    let names = ["One", "Two", "Three", "Four", "Five"];
    let crates = |x: f32| {
        let things: Vec<(u64, &str, f32)> =
            (1..).zip(names).map(|(id, name)| (id, name, x)).collect();
        Version::default().with_level(HOUSE, &things)
    };
    let old = crates(1.0);
    let mut game = old.at_home();
    for name in names {
        carry(&mut game, name, 10.0);
    }
    let save = old.save(&mut game);
    let patched = crates(2.0);
    assert_eq!(patched.said(&save), vec![ReportKind::BothChanged; 5]);

    let tried = Today::pack("trial-many", &patched).says_of(&save);

    assert_one_naming(&tried.conflicts, "translation");
    assert!(tried.conflicts[0].contains("4 others"), "{tried:?}");
}

const LAMP: &str = "component Lamp { float power = 1.0; float oil = 2.0; }";

/// Returns the save of a game of the version whose script is [`LAMP`], a lamp lit in it.
#[track_caller]
fn with_a_lamp() -> SceneFile {
    let old = Version {
        script: Some(LAMP),
        ..with_a_tree(1.0)
    };
    let mut game = old.at_home();
    let lamp = stand(&mut game, "Lamp", 0.0);
    let fields = [
        ("power", ScriptValue::Float(5.0)),
        ("oil", ScriptValue::Float(7.0)),
    ];
    let lit = game.add_declared_component(lamp, "Lamp", &fields);
    lit.expect("the script declares it");
    old.save(&mut game)
}

/// **A component the pack's scripts declare is known**: a field they lost is lost, named.
///
/// A game that knew only what the save says of the component would say nothing.
#[test]
fn a_component_the_packs_scripts_declare_is_known() {
    let save = with_a_lamp();
    assert_eq!(with_a_tree(1.0).said(&save), [], "no script is there");
    let patched = Version {
        script: Some("component Lamp { float power = 1.0; }"),
        ..with_a_tree(1.0)
    };
    assert_eq!(patched.said(&save), [ReportKind::Dropped]);

    let tried = Today::pack("trial-script", &patched).says_of(&save);

    assert_one_naming(&tried.lost, "oil");
    let rest = (tried.refused, tried.conflicts, tried.to_check);
    assert_eq!(rest, Default::default());
}

/// **What costs the player nothing is not said**: a field the save predates took its default.
#[test]
fn what_costs_the_player_nothing_is_not_said() {
    let save = with_a_lamp();
    let patched = Version {
        script: Some("component Lamp { float power = 1.0; float oil = 2.0; int wicks = 1; }"),
        ..with_a_tree(1.0)
    };
    assert_eq!(patched.said(&save), [ReportKind::Defaulted]);

    let tried = Today::pack("trial-defaulted", &patched).says_of(&save);

    assert_says_nothing(&tried);
}

/// How the player stands with the town: what [`Keeper`] keeps outside its world.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Renown {
    points: u32,
}
crate::register_save_section!(Renown, "tests/sdk/trial/renown");

/// The renown of the game a trial runs: the trial builds the app itself.
static RENOWN: LazyLock<Arc<RwLock<Renown>>> = LazyLock::new(Arc::default);

/// A game that provides its renown.
struct Keeper;

impl PhaseProvider for Keeper {}
impl EngineApp for Keeper {
    fn window_config() -> WindowConfig {
        WindowConfig::default()
    }
    fn new() -> Self {
        Keeper
    }
    fn provide(&self, runtime: &mut Runtime) {
        runtime.resources.insert(Arc::clone(&RENOWN));
    }
    fn setup(&mut self, _world: &mut GameWorld, _runtime: &Runtime) {}
    fn update(&mut self, _world: &mut GameWorld, _inputs: &[InputEvent]) {}
}

/// Returns the save of a game of `version` whose renown is of `points`.
#[track_caller]
fn with_renown(version: &Version, points: u32) -> SceneFile {
    std::env::set_var(
        khora_io::profiles::PROFILES_VAR,
        crate::run_default::tests::profiles_scratch(),
    );
    RENOWN.write_recovered().points = points;
    let mut engine = EngineCore::<Keeper>::new();
    engine.bootstrap(Keeper, Runtime::new());
    let game = engine.game_world_mut().expect("the engine runs");
    let save = version.save(game);
    *RENOWN.write_recovered() = Renown::default();
    save
}

/// **A section the app provides is read**, in the one it provides.
#[test]
fn a_section_the_app_provides_is_read() {
    let version = Version::default().with_level(HOUSE, &[]);
    let save = with_renown(&version, 5);
    let sections = SaveFile::read(&save).expect("it reads").sections;
    assert!(sections.contains_key(Renown::NAME), "the save holds it");
    let today = Today::pack("trial-section", &version);

    let tried = today.answer::<Keeper>(&today.keep("slot.ksave", &save));

    assert_says_nothing(&tried);
    assert_eq!(RENOWN.read_recovered().points, 5);
}

/// **A section that does not read refuses its save**, named.
#[test]
fn a_section_that_does_not_read_refuses_its_save() {
    let version = Version::default().with_level(HOUSE, &[]);
    let mut save = SaveFile::read(&with_renown(&version, 5)).expect("it reads");
    save.sections.insert(Renown::NAME.to_owned(), vec![0xC1]);

    let tried = Today::pack("trial-section-unread", &version).says_of(&save.to_file());

    let refused = tried.refused.expect("the game would not load");
    assert!(refused.contains(Renown::NAME), "{refused}");
}
