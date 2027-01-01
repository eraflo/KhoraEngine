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

//! What a script's lists and its fields' rules become when a game is saved, its level patched
//! and the save loaded.

use khora_core::asset::AssetUUID;
use khora_core::ecs::PersistentId;
use khora_core::merge::MergeRule;
use khora_core::scene::{SceneFile, SerializationGoal};
use khora_core::script::ScriptValue;
use khora_data::ecs::{Name, Transform, World};
use khora_data::scene::record::ReportKind;
use khora_io::script::declarations::{apply_declarations, DeclaredComponents, ScriptDeclarations};
use khora_io::script::mirror::PreludeLoader;
use khora_io::serialization::SerializationService;
use khora_script::{compile_module, MemoryLoader};

use crate::game_saves::GOALS;

const MODULE: &str = "hero.erg";

/// The hero's component: one list merged, one field per rule.
const HERO: &str = "component Hero {
    string[] items = [];
    [Merge(Relative)] int gold = 0;
    [Merge(Highest)] int wave = 0;
    [Merge(Keep)] string[] letters = [];
}";

/// The identity of the hero.
fn id() -> PersistentId {
    PersistentId::authored(1)
}

/// Registers what `source` declares in `world`, as the engine does once it compiles.
fn declare(world: &mut World, state: &mut DeclaredComponents, source: &str) {
    let loader = PreludeLoader::new(MemoryLoader::new().with(MODULE, source));
    let result = compile_module(&loader, MODULE);
    let program = result.program;
    let program = program.unwrap_or_else(|| panic!("it compiles: {:?}", result.diagnostics));
    let declarations = ScriptDeclarations {
        module: MODULE.to_owned(),
        components: program.declared,
    };
    apply_declarations(world, state, &[declarations]);
}

/// A list of texts.
fn texts(texts: &[&str]) -> ScriptValue {
    let texts = texts
        .iter()
        .map(|text| ScriptValue::Str((*text).to_owned()));
    ScriptValue::Array(texts.collect())
}

/// What the hero holds: its items, its gold, its best wave and its letters.
type Held<'h> = (&'h [&'h str], i64, i64, &'h [&'h str]);

/// Writes what the hero of `world` holds.
fn hold(world: &mut World, (items, gold, wave, letters): Held<'_>) {
    let hero = world.entity_with_id(id()).expect("the hero");
    let key = world.components().key_named("Hero").expect("declared");
    let values = [
        texts(items),
        ScriptValue::Int(gold),
        ScriptValue::Int(wave),
        texts(letters),
    ];
    let mut row = world.row_mut(hero, key).expect("it holds one");
    for (slot, value) in values.iter().enumerate() {
        row.set_field(slot, value).expect("the value fits");
    }
}

/// Returns what the hero of `world` holds, in the order of its fields.
fn held(world: &World) -> Vec<ScriptValue> {
    let hero = world.entity_with_id(id()).expect("the hero");
    let key = world.components().key_named("Hero").expect("declared");
    let row = world.row(hero, key).expect("it holds one");
    (0..4).map(|slot| row.field(slot).expect("held")).collect()
}

/// Returns the rules `world` knows the fields of the hero's component by.
fn rules(world: &World) -> Vec<Option<MergeRule>> {
    let key = world.components().key_named("Hero").expect("declared");
    let vtable = world.components().vtable(key).expect("declared");
    let layout = vtable.columns.packed().expect("a script's");
    (0..layout.fields().len())
        .map(|slot| layout.merge(slot))
        .collect()
}

/// Returns a world whose hero holds `values`, written by `source`.
fn with_a_hero(source: &str, values: Held<'_>) -> World {
    let mut world = World::new();
    declare(&mut world, &mut DeclaredComponents::default(), source);
    let hero = world.spawn((Transform::identity(), Name::new("Hero")));
    world.set_persistent_id(hero, id());
    let key = world.components().key_named("Hero").expect("declared");
    world
        .add_runtime_component(hero, key, &ScriptValue::Unit)
        .expect("it had none");
    hold(&mut world, values);
    world
}

/// Returns `world` as a level's file, written for `goal` unless its encoding holds no level.
fn level_of(world: &World, goal: SerializationGoal) -> SceneFile {
    let goal = match goal {
        SerializationGoal::FastestLoad => SerializationGoal::EditorInterchange,
        goal => goal,
    };
    let file = SerializationService::new().save_world(world, goal);
    file.expect("the scene saves")
}

/// The world the game is loaded in knows nothing of the script: its files say it all.
#[test]
fn a_patched_level_and_a_save_are_merged_by_the_scripts_rules() {
    let service = SerializationService::new();
    let level = AssetUUID::new_v5("levels/house.kscene");
    for goal in GOALS {
        let mut world = with_a_hero(HERO, (&["sword", "potion"], 100, 3, &["a"]));
        let authored = level_of(&world, goal);
        hold(&mut world, (&["sword", "bow"], 130, 5, &["a", "b"]));
        let save = service.save_game(&world, level, &authored, goal);
        let save = save.expect("the game saves");
        let mut patched = World::new();
        let opened = service.load_world(&authored, &mut patched);
        opened.expect("the scene opens");
        let today = (&["sword", "shield", "potion"][..], 150, 4, &["a", "c"][..]);
        hold(&mut patched, today);

        let mut loaded = World::new();
        let report = service
            .load_game(&mut loaded, &save, level, &level_of(&patched, goal))
            .unwrap_or_else(|error| panic!("{goal:?}: the game loads: {error}"));

        let expected = [
            texts(&["sword", "shield", "bow"]),
            ScriptValue::Int(180),
            ScriptValue::Int(5),
            texts(&["a", "b"]),
        ];
        assert_eq!(held(&loaded), expected, "{goal:?}");
        let told = report
            .entries
            .iter()
            .map(|one| (one.path.as_str(), &one.kind));
        let both = [("letters", &ReportKind::BothChanged)];
        assert!(told.eq(both), "{goal:?}: {:?}", report.entries);
        assert_eq!(rules(&loaded), rules(&world), "{goal:?}");
        assert_eq!(rules(&loaded)[1], Some(MergeRule::Relative), "{goal:?}");
    }
}

/// Nothing else of the component changes, so its rows stay as they are.
#[test]
fn a_rule_given_while_the_game_runs_is_known() {
    let (mut world, mut state) = (World::new(), DeclaredComponents::default());
    for (rule, expected) in [
        ("", None),
        ("[Merge(Relative)]", Some(MergeRule::Relative)),
        ("[Merge(Highest)]", Some(MergeRule::Highest)),
        ("", None),
    ] {
        let source = format!("component Hero {{ {rule} int gold = 7; }}");
        declare(&mut world, &mut state, &source);
        assert_eq!(rules(&world), [expected], "{source}");
    }
}

/// The patch gives the script one more field as well, so its level is saved under another
/// declaration than the game was.
#[test]
fn a_scripts_rules_hold_over_a_level_saved_again_with_one_more_field() {
    let service = SerializationService::new();
    let level = AssetUUID::new_v5("levels/house.kscene");
    let newer = HERO.replace("[] letters = [];", "[] letters = []; int medals = 2;");
    assert_ne!(newer, HERO);
    let goal = SerializationGoal::HumanReadableDebug;
    let mut world = with_a_hero(HERO, (&["sword"], 100, 3, &["a"]));
    let authored = level_of(&world, goal);
    hold(&mut world, (&["sword", "bow"], 130, 5, &["a", "b"]));
    let save = service.save_game(&world, level, &authored, goal);
    let save = save.expect("the game saves");
    let patched = with_a_hero(&newer, (&["sword", "shield"], 150, 9, &["a", "c"]));

    let mut loaded = World::new();
    let report = service
        .load_game(&mut loaded, &save, level, &level_of(&patched, goal))
        .expect("the game loads");

    let expected = [
        texts(&["sword", "shield", "bow"]),
        ScriptValue::Int(180),
        ScriptValue::Int(9),
        texts(&["a", "b"]),
    ];
    assert_eq!(held(&loaded), expected, "{:?}", report.entries);
}
