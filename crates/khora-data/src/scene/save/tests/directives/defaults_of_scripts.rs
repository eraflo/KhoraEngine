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

//! A field a script added to a component since the save starts at the value the studio gives.

use khora_core::script::ScriptValue;

use super::*;
use crate::ecs::{
    ComponentProvenance, FieldKind, PackedField, PackedLayout, RuntimeComponentDecl, SemanticDomain,
};

/// The component a script declares.
const PLATING: &str = "SavePlating";

/// Declares in `world` the script's component, of `fields`.
fn declare(world: &mut World, fields: &[(&str, FieldKind, ScriptValue)]) {
    let fields = fields.iter().map(|(name, kind, default)| PackedField {
        name: (*name).to_owned(),
        kind: *kind,
        default: default.clone(),
    });
    let declared = world.register_runtime_component(RuntimeComponentDecl {
        name: PLATING.to_owned(),
        domain: SemanticDomain::Script,
        provenance: ComponentProvenance::Authored,
        resumable: false,
        layout: PackedLayout::new(fields.collect()).expect("a valid layout"),
    });
    declared.expect("it registers");
}

/// Returns the save of a game with an entity called `Made` whose plating has a weight of 3 alone.
fn plated() -> SceneFile {
    let mut game = Game::start(&Files::new());
    declare(
        &mut game.world,
        &[("weight", FieldKind::Int, ScriptValue::Int(0))],
    );
    let one = game.world.spawn((placed(0.0), Name::new("Made")));
    let key = game
        .world
        .components()
        .key_named(PLATING)
        .expect("declared");
    let value = ScriptValue::Struct(vec![("weight".to_owned(), ScriptValue::Int(3))]);
    let given = game.world.add_runtime_component(one, key, &value);
    given.expect("it had none");
    game.save()
}

/// Loads `save` over `files` in a world whose script gives plating two fields more; returns what
/// the fields of the one plating hold, and what the load said.
#[track_caller]
fn loaded(save: &SceneFile, files: &Files) -> (Vec<ScriptValue>, Vec<ReportEntry>) {
    let mut world = World::new();
    declare(
        &mut world,
        &[
            ("weight", FieldKind::Int, ScriptValue::Int(0)),
            ("wear", FieldKind::Int, ScriptValue::Int(1)),
            ("shine", FieldKind::Float, ScriptValue::Float(0.5)),
        ],
    );
    let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
    let house = file(&files.levels[&asset(HOUSE)]);
    let game = GameToOpen {
        save,
        level: Some((asset(HOUSE), &house)),
        levels: files,
        without: &[],
    };
    let read = prepare_save_with(&catalog, hold, game, files);
    let (prepared, mut said, _) = read.expect("it reads");
    said.extend(prepared.commit(&mut world, Identity::Keep).report.entries);
    let key = world.components().key_named(PLATING).expect("declared");
    let is_made = |one: &EntityId| world.get::<Name>(*one) == Some(&Name::new("Made"));
    let one = world.iter_entities().find(is_made).expect("it is there");
    let row = world.row(one, key).expect("it has its plating");
    let held = (0..3).map(|at| row.field(at).expect("a field")).collect();
    (held, said)
}

/// Fails unless each `path` of the plating, started at `value`, leaves its three fields as told.
#[track_caller]
fn assert_started(cases: &[(&str, &str, [ScriptValue; 3])]) {
    let save = plated();
    for (path, value, expected) in cases {
        let start = format!(
            "Default(name: \"start\", component: \"{PLATING}\", path: \"{path}\", value: {value})"
        );

        let (held, said) = loaded(&save, &saying(&Files::new(), &[start]));

        let is_unmet =
            |entry: &&ReportEntry| matches!(entry.kind, ReportKind::DirectiveUnmet { .. });
        assert_eq!(said.iter().find(is_unmet), None, "{path}: {value}");
        assert_eq!(held, expected, "{path}: {value}");
    }
}

/// Returns what a plating holds, by field.
fn plating(weight: i64, wear: i64, shine: f32) -> [ScriptValue; 3] {
    [
        ScriptValue::Int(weight),
        ScriptValue::Int(wear),
        ScriptValue::Float(shine),
    ]
}

/// **A value is written plain for a script's field**: it starts the field the save lacks, and that
/// one alone.
#[test]
fn a_scripts_field_starts_at_a_plain_value() {
    let (held, _) = loaded(&plated(), &Files::new());
    assert_eq!(held, plating(3, 1, 0.5), "no directive");

    assert_started(&[
        ("wear", "50", plating(3, 50, 0.5)),
        ("shine", "2.5", plating(3, 1, 2.5)),
        ("weight", "50", plating(3, 1, 0.5)),
    ]);
}

/// **A value is written as a text scene writes it for a script's field too**: with its kind.
#[test]
fn a_scripts_field_starts_at_a_value_with_its_kind() {
    assert_started(&[
        ("wear", "{\"Int\": 50}", plating(3, 50, 0.5)),
        ("shine", "{\"Float\": 2.5}", plating(3, 1, 2.5)),
    ]);
}

/// **A field no script declares is said**, for a value to start and for one to forget.
#[test]
fn a_field_no_script_declares_is_said() {
    let save = plated();
    let start =
        format!("Default(name: \"start\", component: \"{PLATING}\", path: \"wera\", value: 50)");
    let gone = forget("gone", level_of(1), id(CRATE), PLATING, Some("wera"));
    for directive in [start, gone] {
        let (_, said) = loaded(
            &save,
            &saying(&Files::new(), std::slice::from_ref(&directive)),
        );

        let is_unmet =
            |entry: &&ReportEntry| matches!(entry.kind, ReportKind::DirectiveUnmet { .. });
        assert_eq!(
            said.iter().filter(is_unmet).count(),
            1,
            "{directive}: {said:?}"
        );
    }
}
