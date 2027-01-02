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

//! Records of several versions of one script meeting in a load: each value
//! arrives with its own type, and the world that loads them decides.

use std::collections::HashSet;

use khora_core::asset::{kinds, AssetKind, AssetUUID, NamedAsset};
use khora_core::script::{ErgonType, ScriptAsset, ScriptValue};
use khora_data::ecs::{
    ComponentProvenance, FieldKind, Name, PackedField, PackedLayout, RuntimeComponentDecl,
    SemanticDomain, Transform,
};
use khora_data::scene::record::{ReportEntry, ReportKind};
use khora_data::scene::{
    capture_save, compose_reporting, expand, expand_reporting, lay_stamp, lay_stamp_at,
    prepare_game, read_save_file, write_save_file, SaveRecord, StampSource,
};

use super::declared_components::{attach, entity_field, field_of, set_field, with_fields, NO_ONE};
use super::stamp_sample::{entity, id, save, Library};
use super::*;

const GUARD: &str = "Guard";
const STATE: &str = "Guard#state";

/// A field of a version of the script: its name, its type and its default.
type Field = (&'static str, ErgonType, ScriptValue);

fn int(name: &'static str, default: i64) -> Field {
    (name, ErgonType::Int, ScriptValue::Int(default))
}

fn float(name: &'static str, default: f32) -> Field {
    (name, ErgonType::Float, ScriptValue::Float(default))
}

fn words(name: &'static str, default: &str) -> Field {
    (name, ErgonType::Str, ScriptValue::Str(default.to_owned()))
}

fn an_entity(name: &'static str) -> Field {
    (name, ErgonType::Entity, ScriptValue::Entity(NO_ONE))
}

fn an_asset(name: &'static str, kind: AssetKind) -> Field {
    let optional = ErgonType::Optional(Box::new(ErgonType::Asset(kind)));
    (name, optional, ScriptValue::Null)
}

/// The project asset called `name`, of `kind`.
fn asset(name: &str, kind: AssetKind) -> ScriptValue {
    let uuid = AssetUUID::new_v5(&format!("assets/{name}"));
    ScriptValue::Asset(ScriptAsset::new(NamedAsset::asset(uuid, kind)))
}

/// Declares `component` in `world` with `fields`, as a behavior's state when `is_state`.
fn declare_typed(world: &mut World, component: &str, fields: &[Field], is_state: bool) {
    let packed = fields.iter().map(|(name, ty, default)| PackedField {
        name: (*name).to_owned(),
        kind: FieldKind::of(ty),
        default: default.clone(),
    });
    let types = fields.iter().map(|(_, ty, _)| ty.clone()).collect();
    let layout = PackedLayout::typed(packed.collect(), types).expect("a valid layout");
    world
        .register_runtime_component(RuntimeComponentDecl {
            name: component.to_owned(),
            domain: SemanticDomain::Script,
            provenance: match is_state {
                true => ComponentProvenance::Runtime,
                false => ComponentProvenance::Authored,
            },
            resumable: is_state,
            layout,
        })
        .unwrap_or_else(|e| panic!("`{component}` registers: {e}"));
}

/// A world whose scripts declare `Guard` with `fields`.
fn declaring(fields: &[Field]) -> World {
    let mut world = World::new();
    declare_typed(&mut world, GUARD, fields, false);
    world
}

/// Gives `world` an authored entity named `name`, its `Guard` holding `values`.
fn guard(world: &mut World, name: &str, values: &[(&str, ScriptValue)]) -> PersistentId {
    let guard = world.spawn((Transform::identity(), Name::new(name)));
    attach(world, guard, GUARD, with_fields(values));
    world.mark_authored(guard).expect("authored")
}

/// The stamp of one guard holding `values`, saved while the script declared `fields`.
fn stamp_of(fields: &[Field], values: &[(&str, ScriptValue)]) -> SceneRecord {
    let mut world = declaring(fields);
    guard(&mut world, "Stamped", values);
    capture_world(&world).expect("captures")
}

/// `record` opened under `fields`.
fn opened(record: &SceneRecord, fields: &[Field]) -> World {
    let mut world = declaring(fields);
    apply(&mut world, record, Identity::Keep).expect("the record opens");
    world
}

/// Sets the field `name` of the guard known as `of`.
fn set(world: &mut World, of: PersistentId, name: &str, value: ScriptValue) {
    let guard = entity(world, of);
    set_field(world, guard, GUARD, name, value);
}

/// What the field `name` of the guard known as `of` holds.
fn held(world: &World, of: PersistentId, name: &str) -> Option<ScriptValue> {
    field_of(world, entity(world, of), GUARD, name)
}

/// Lays `stamp` in `world` as a running game does, and returns its root's identity.
fn lay_in_play(world: &mut World, stamp: AssetUUID, stamps: &Library) -> PersistentId {
    let root = world.reserver().reserve();
    lay_stamp_at(world, root, stamp, stamps).expect("the stamp is laid");
    id(world, root)
}

/// The game `world`, started from `level`, saved.
fn saved(world: &World, level: &SceneRecord, stamps: &Library) -> SaveRecord {
    capture_save(world, AssetUUID::new(), level, stamps).expect("the game saves")
}

/// Loads `game` over `level` into `scripts`, and returns all that was said of it:
/// by the composition first, then by the load.
#[track_caller]
fn load(
    level: &SceneRecord,
    game: &SaveRecord,
    stamps: &Library,
    mut scripts: World,
) -> (World, Vec<ReportEntry>, Vec<ReportEntry>) {
    let (record, composed) = compose_reporting(level, game, stamps).expect("the game composes");
    let applied = prepare_game(&mut scripts, &record)
        .expect("the game loads")
        .commit(&mut scripts, Identity::Keep);
    (scripts, composed, applied.report.entries)
}

/// What is said of the field `path` of the guard known as `of`.
fn about(of: PersistentId, path: &str, kind: ReportKind) -> ReportEntry {
    ReportEntry {
        entity: Some(of),
        component: Some(GUARD.to_owned()),
        path: path.to_owned(),
        kind,
    }
}

/// Asserts `report` holds exactly `expected`, in any order.
#[track_caller]
fn assert_said(report: &[ReportEntry], expected: &[ReportEntry], context: &str) {
    let sorted = |entries: &[ReportEntry]| {
        let mut lines: Vec<String> = entries.iter().map(|one| format!("{one:?}")).collect();
        lines.sort();
        lines
    };
    assert_eq!(sorted(report), sorted(expected), "{context}");
}

/// `value` as a record holds it.
fn written(value: ScriptValue) -> Record {
    let ty = ("value", ErgonType::Any, ScriptValue::Null);
    let record = stamp_of(&[ty], &[("value", value)]);
    let page = record.pages.iter().find_map(|page| {
        let at = page.components.iter().position(|name| name == GUARD)?;
        page.columns[at].first()
    });
    match page.map(|cell| &**cell) {
        Some(Record::Struct { fields, .. }) => fields[0].1.clone(),
        other => panic!("a guard is a struct, not {other:?}"),
    }
}

/// Puts `value` in the field `name` of the guard `of` that `record` holds, whatever its type.
#[track_caller]
fn damage(record: &mut SceneRecord, of: PersistentId, name: &str, value: ScriptValue) {
    for page in &mut record.pages {
        let Some(at) = page.components.iter().position(|name| name == GUARD) else {
            continue;
        };
        let Some(row) = page.rows.iter().position(|id| *id == of) else {
            continue;
        };
        let Record::Struct { fields, .. } = &mut *page.columns[at][row] else {
            panic!("a guard is a struct");
        };
        let field = fields.iter_mut().find(|(known, _)| known == name);
        field.expect("the guard has the field").1 = written(value);
        return;
    }
    panic!("the record holds no guard {of:?}");
}

/// The fields the guard `of` has in `record`, by name.
fn names_of(record: &SceneRecord, of: PersistentId) -> HashSet<&str> {
    let cell = record.pages.iter().find_map(|page| {
        let at = page.components.iter().position(|name| name == GUARD)?;
        let row = page.rows.iter().position(|id| *id == of)?;
        Some(&page.columns[at][row])
    });
    match cell.map(|cell| &**cell) {
        Some(Record::Struct { fields, .. }) => fields.iter().map(|(name, _)| &**name).collect(),
        other => panic!("a guard is a struct, not {other:?}"),
    }
}

/// The level and its stamp were both saved again after the game, or one of them, under a
/// script that has no `mana` left, made `hp` a float and added `armour`.
///
/// The game's `hp` comes back everywhere and its `mana` is said dropped once; `armour` is
/// what its author gave it last.
#[test]
fn a_level_and_its_stamps_saved_again_by_a_newer_script_take_the_games_values() {
    let first = [int("hp", 10)];
    let games = [int("hp", 10), int("mana", 1)];
    let newest = [float("hp", 10.0), int("armour", 5)];
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, stamp_of(&first, &[("hp", ScriptValue::Int(8))]));
    let mut author = declaring(&first);
    let placed = guard(&mut author, "Placed", &[("hp", ScriptValue::Int(7))]);
    let untouched = guard(&mut author, "Untouched", &[("hp", ScriptValue::Int(6))]);
    let root = lay_stamp(&mut author, stamp, &library).expect("the stamp is laid");
    let imprint = id(&author, root);
    let scene = save(&author, &library);

    let level = expand(&scene, &library).expect("the level expands");
    let mut playing = opened(&level, &games);
    let copy = lay_in_play(&mut playing, stamp, &library);
    let played = [(placed, 3), (imprint, 4), (copy, 5)];
    for (guard, hp) in played {
        set(&mut playing, guard, "hp", ScriptValue::Int(hp));
        set(&mut playing, guard, "mana", ScriptValue::Int(90 + hp));
    }
    let game = saved(&playing, &level, &library);

    for (stamps_again, level_again) in [(true, true), (true, false), (false, true)] {
        let context = format!("the stamp again: {stamps_again}, the level: {level_again}");
        let mut library = library.clone();
        if stamps_again {
            let mut stamped = opened(&library.stamp(stamp).expect("known"), &newest);
            let root = id(&stamped, stamped.iter_entities().next().expect("a guard"));
            set(&mut stamped, root, "armour", ScriptValue::Int(9));
            library = library.with(stamp, capture_world(&stamped).expect("captures"));
        }
        let mut scene = scene.clone();
        if level_again {
            let expanded = expand(&scene, &library).expect("expands");
            let mut again = opened(&expanded, &newest);
            for guard in [placed, untouched, imprint] {
                set(&mut again, guard, "armour", ScriptValue::Int(8));
            }
            scene = save(&again, &library);
        }
        let level = expand(&scene, &library).expect("the level expands");

        let (loaded, composed, applied) = load(&level, &game, &library, declaring(&newest));

        for (guard, hp) in [(placed, 3.0), (imprint, 4.0), (copy, 5.0), (untouched, 6.0)] {
            let hp = Some(ScriptValue::Float(hp));
            assert_eq!(held(&loaded, guard, "hp"), hp, "{context}: {guard:?}");
        }
        let of_level = if level_again { 8 } else { 5 };
        let of_stamp = if stamps_again { 9 } else { 5 };
        let of_imprint = if level_again { 8 } else { of_stamp };
        for (guard, armour) in [
            (placed, of_level),
            (untouched, of_level),
            (imprint, of_imprint),
            (copy, of_stamp),
        ] {
            let armour = Some(ScriptValue::Int(armour));
            assert_eq!(
                held(&loaded, guard, "armour"),
                armour,
                "{context}: {guard:?}"
            );
        }
        let said: Vec<ReportEntry> = composed.into_iter().chain(applied).collect();
        for (guard, _) in played {
            let dropped = about(guard, "mana", ReportKind::Dropped);
            let times = said.iter().filter(|entry| **entry == dropped).count();
            assert_eq!(times, 1, "{context}: {guard:?} in {said:?}");
        }
        let disagreed = |entry: &&ReportEntry| {
            !matches!(
                entry.kind,
                ReportKind::Dropped | ReportKind::Widened | ReportKind::Defaulted
            )
        };
        assert_eq!(said.iter().find(disagreed), None, "{context}");
    }
}

/// A level not saved since the game reads as the game had read it, the guards no one
/// touched included: nothing is said, and each holds the fields of the game's script.
#[test]
fn a_level_not_saved_since_loads_without_a_word() {
    let first = [int("hp", 10), int("power", 5), words("cry", "halt")];
    let today = [float("hp", 10.0), words("cry", "halt"), int("mana", 1)];
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, stamp_of(&first, &[("hp", ScriptValue::Int(8))]));
    let mut author = declaring(&first);
    let placed = guard(&mut author, "Placed", &[("power", ScriptValue::Int(99))]);
    let untouched = guard(&mut author, "Untouched", &[("hp", ScriptValue::Int(6))]);
    let root = lay_stamp(&mut author, stamp, &library).expect("the stamp is laid");
    let imprint = id(&author, root);
    let level = expand(&save(&author, &library), &library).expect("expands");
    let mut playing = opened(&level, &today);
    set(&mut playing, placed, "mana", ScriptValue::Int(42));
    let game = saved(&playing, &level, &library);

    for (name, encoding) in every_encoding() {
        let file = write_save_file(&game, encoding).unwrap_or_else(|e| panic!("{name}: {e}"));
        let game = read_save_file(&file).unwrap_or_else(|e| panic!("{name}: {e}"));
        let (record, _) = compose_reporting(&level, &game, &library).expect("composes");
        for guard in [placed, untouched, imprint] {
            let names = HashSet::from(["hp", "cry", "mana"]);
            assert_eq!(names_of(&record, guard), names, "{name}: {guard:?}");
        }

        let (loaded, composed, applied) = load(&level, &game, &library, declaring(&today));

        assert_eq!((composed, applied), (vec![], vec![]), "{name}");
        for (guard, hp, mana) in [(placed, 10.0, 42), (untouched, 6.0, 1), (imprint, 8.0, 1)] {
            assert_eq!(held(&loaded, guard, "hp"), Some(ScriptValue::Float(hp)));
            assert_eq!(held(&loaded, guard, "mana"), Some(ScriptValue::Int(mana)));
        }
    }
}

/// A field `it` the level typed otherwise since the game: what is tried, the field of the
/// game, its value there, the level's fields since, the value loaded (`None` for the
/// level's own) and what is said of it.
type Retyped = (
    &'static str,
    Field,
    ScriptValue,
    Vec<Field>,
    Option<ScriptValue>,
    Option<ReportKind>,
);

/// The level was saved again and says what its field is: the game's value takes that type
/// where it has one there, said `Widened` when it was converted; else the level's stands, and
/// the game's is said `Dropped`, once.
#[test]
fn a_value_takes_the_type_the_level_gave_its_field_since() {
    use ReportKind::{Dropped, Widened};
    let sound = || asset("horn", kinds::SOUND);
    let optional = |ty: ErgonType| ErgonType::Optional(Box::new(ty));
    let many = 16_777_217; // No float is exactly it.
    let same = ScriptValue::Int(3);
    #[rustfmt::skip]
    let cases: Vec<Retyped> = vec![
        ("an int, now a float", int("it", 7), same.clone(), vec![float("it", 7.0)],
            Some(ScriptValue::Float(3.0)), Some(Widened)),
        ("an int no float is", int("it", 7), ScriptValue::Int(many), vec![float("it", 7.0)], None,
            Some(Dropped)),
        ("an int, now an optional one", int("it", 7), same.clone(),
            vec![("it", optional(ErgonType::Int), ScriptValue::Null)], Some(same.clone()), None),
        ("an int, now anything", int("it", 7), same.clone(),
            vec![("it", ErgonType::Any, ScriptValue::Null)], Some(same.clone()), None),
        ("a float, now an int", float("it", 7.0), ScriptValue::Float(2.5), vec![int("it", 7)], None,
            Some(Dropped)),
        ("a float, now words", float("it", 7.0), ScriptValue::Float(2.5), vec![words("it", "seven")],
            None, Some(Dropped)),
        ("a sound, now a mesh", an_asset("it", kinds::SOUND), sound(),
            vec![an_asset("it", kinds::MESH)], None, Some(Dropped)),
        ("a sound, still one", an_asset("it", kinds::SOUND), sound(),
            vec![an_asset("it", kinds::SOUND), int("new", 1)], Some(sound()), None),
        ("a field that is gone", int("it", 7), same, vec![int("new", 1)], None, Some(Dropped)),
    ];
    for (what, before, value, since, expected, said) in cases {
        let mut author = declaring(std::slice::from_ref(&before));
        let placed = guard(&mut author, "Placed", &[]);
        let level = capture_world(&author).expect("captures");
        let mut playing = opened(&level, std::slice::from_ref(&before));
        set(&mut playing, placed, "it", value);
        let game = saved(&playing, &level, &Library::default());
        let again = opened(&level, &since);
        let of_level = held(&again, placed, "it");
        let level = capture_world(&again).expect("captures");

        let (loaded, composed, applied) =
            load(&level, &game, &Library::default(), declaring(&since));

        assert_eq!(
            held(&loaded, placed, "it"),
            expected.or(of_level),
            "{what}: {composed:?}"
        );
        let said: Vec<ReportEntry> = said
            .into_iter()
            .map(|kind| about(placed, "it", kind))
            .collect();
        assert_eq!((composed, applied), (said, vec![]), "{what}");
    }
}

/// A level saved again by a script that only gave a field another type has not changed its
/// value: the game's alone did, and there is no disagreement to report.
#[test]
fn a_level_that_only_changed_a_fields_type_disagrees_with_nothing() {
    let before = [int("hp", 7), float("aim", 1.0)];
    let since = [float("hp", 7.0), ("aim", ErgonType::Any, ScriptValue::Null)];
    let mut author = declaring(&before);
    let placed = guard(&mut author, "Placed", &[]);
    let level = capture_world(&author).expect("captures");
    let mut playing = opened(&level, &before);
    set(&mut playing, placed, "hp", ScriptValue::Int(3));
    set(&mut playing, placed, "aim", ScriptValue::Float(2.5));
    let game = saved(&playing, &level, &Library::default());
    let level = capture_world(&opened(&level, &since)).expect("captures");

    let (loaded, composed, applied) = load(&level, &game, &Library::default(), declaring(&since));

    let held = ["hp", "aim"].map(|name| held(&loaded, placed, name));
    let played = [ScriptValue::Float(3.0), ScriptValue::Float(2.5)].map(Some);
    assert_eq!(held, played);
    let widened = about(placed, "hp", ReportKind::Widened);
    assert_eq!((composed, applied), (vec![widened], vec![]));
}

/// Both the game and the level saved again since changed a field, a float in the latter: the
/// game's value stands, and the disagreement is still seen through the change of type.
#[test]
fn a_value_both_sides_changed_is_a_disagreement_across_versions() {
    let (before, since) = ([int("hp", 7)], [float("hp", 7.0)]);
    let mut author = declaring(&before);
    let placed = guard(&mut author, "Placed", &[]);
    let level = capture_world(&author).expect("captures");
    let mut playing = opened(&level, &before);
    set(&mut playing, placed, "hp", ScriptValue::Int(3));
    let game = saved(&playing, &level, &Library::default());
    let mut again = opened(&level, &since);
    set(&mut again, placed, "hp", ScriptValue::Float(8.5));
    let level = capture_world(&again).expect("captures");

    let (loaded, composed, applied) = load(&level, &game, &Library::default(), declaring(&since));

    let hp = held(&loaded, placed, "hp");
    assert_eq!(hp, Some(ScriptValue::Float(3.0)), "{composed:?}");
    let widened = about(placed, "hp", ReportKind::Widened);
    let disagreed = about(placed, "hp", ReportKind::BothChanged);
    assert_said(&composed, &[widened, disagreed], "the composition");
    assert_eq!(applied, []);
}

/// Two stamps give `aim` two types, an int then a float: each copy keeps its own value
/// in every encoding, and the world that opens them reads both as it declares the field.
#[test]
fn a_field_two_stamps_type_differently_keeps_each_value() {
    let whole = 16_777_217; // No float is exactly it.
    let (older, newer) = (AssetUUID::new(), AssetUUID::new());
    let library = Library::default()
        .with(
            older,
            stamp_of(&[int("aim", 1)], &[("aim", ScriptValue::Int(whole))]),
        )
        .with(
            newer,
            stamp_of(&[float("aim", 1.0)], &[("aim", ScriptValue::Float(2.5))]),
        );
    // As many copies as orders two stamps can be laid in.
    for order in [[older, newer], [newer, older]] {
        let mut author = World::new();
        let roots = order.map(|stamp| {
            let root = lay_stamp(&mut author, stamp, &library).expect("laid");
            id(&author, root)
        });
        // Linked to as they are: no version of the script read them yet.
        let mut scene = save(&author, &library);
        for imprint in &mut scene.imprints {
            imprint.sheet = Default::default();
        }
        let (record, report) = expand_reporting(&scene, &library).expect("expands");
        assert_eq!(report, []);
        let of = |stamp| roots[order.iter().position(|one| *one == stamp).expect("laid")];
        let (whole_one, half) = (of(older), of(newer));
        for (name, encoding) in every_encoding() {
            let record = through(&record, name, encoding);
            let context = format!(
                "{name}, the int {}",
                ["first", "last"][usize::from(order[1] == older)]
            );

            let mut any = World::new();
            apply(&mut any, &record, Identity::Keep).expect("opens");
            let aims = [whole_one, half].map(|guard| held(&any, guard, "aim"));
            let own = [ScriptValue::Int(whole), ScriptValue::Float(2.5)].map(Some);
            assert_eq!(aims, own, "{context}: declared by the file");

            let ints = opened(&record, &[int("aim", 1)]);
            let aims = [whole_one, half].map(|guard| held(&ints, guard, "aim"));
            let read = [ScriptValue::Int(whole), ScriptValue::Int(1)].map(Some);
            assert_eq!(aims, read, "{context}: 2.5 is no int");

            let floats = opened(&record, &[float("aim", 1.0)]);
            let aims = [whole_one, half].map(|guard| held(&floats, guard, "aim"));
            let read = [ScriptValue::Float(1.0), ScriptValue::Float(2.5)].map(Some);
            assert_eq!(aims, read, "{context}: no float is that int");
        }
    }
}

/// Copies made in play of two stamps that give `aim` two types load as the game had them,
/// the float the older one was given in play included.
#[test]
fn a_game_keeps_the_copies_of_stamps_that_type_a_field_differently() {
    let today = [float("aim", 1.0)];
    let (older, newer) = (AssetUUID::new(), AssetUUID::new());
    let library = Library::default()
        .with(
            older,
            stamp_of(&[int("aim", 1)], &[("aim", ScriptValue::Int(4))]),
        )
        .with(newer, stamp_of(&today, &[("aim", ScriptValue::Float(2.5))]));
    for order in [[older, newer, older], [newer, older, older]] {
        let mut playing = declaring(&today);
        let copies = order.map(|stamp| (stamp, lay_in_play(&mut playing, stamp, &library)));
        let last = copies[2].1;
        set(&mut playing, last, "aim", ScriptValue::Float(0.5));
        let level = SceneRecord::default();
        let game = saved(&playing, &level, &library);
        assert_eq!(game.imprints.len(), 3, "premise: each copy is a link");

        let (loaded, composed, applied) = load(&level, &game, &library, declaring(&today));

        for (stamp, copy) in copies {
            let aim = match (copy == last, stamp == newer) {
                (true, _) => 0.5,
                (false, true) => 2.5,
                (false, false) => 4.0,
            };
            assert_eq!(held(&loaded, copy, "aim"), Some(ScriptValue::Float(aim)));
        }
        let said: Vec<ReportEntry> = composed.into_iter().chain(applied).collect();
        let lost = said.iter().find(|entry| entry.kind != ReportKind::Widened);
        assert_eq!(lost, None);
    }
}

/// A behavior's state, saved under one version of its script and resumed under the next: what
/// both hold goes on, an endless timer included, what the next dropped is said once.
///
/// The state an older level holds by mistake is no part of a scene, and gives nothing.
#[test]
fn a_behaviors_state_goes_on_under_the_next_version() {
    let guards = [int("hp", 10)];
    let oldest = [int("step", 0), words("mood", "calm")];
    let games = [int("step", 0), float("timer", 0.0), int("former", 1)];
    let next = [float("step", 0.0), float("timer", 0.0), int("fresh", 4)];
    let scripts = |state: &[Field]| {
        let mut world = declaring(&guards);
        declare_typed(&mut world, STATE, state, true);
        world
    };
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, stamp_of(&guards, &[]));

    let mut author = scripts(&oldest);
    let placed = guard(&mut author, "Placed", &[]);
    let level = capture_world(&author).expect("captures");
    let mut playing = scripts(&games);
    apply(&mut playing, &level, Identity::Keep).expect("the level opens");
    let copy = lay_in_play(&mut playing, stamp, &library);
    for (guard, step) in [(placed, 2), (copy, 3)] {
        let guard = entity(&playing, guard);
        let state = with_fields(&[
            ("step", ScriptValue::Int(step)),
            ("timer", ScriptValue::Float(f32::INFINITY)),
            ("former", ScriptValue::Int(6)),
        ]);
        attach(&mut playing, guard, STATE, state);
    }
    let game = saved(&playing, &level, &library);

    // The level's file, holding a state all the same.
    let on = entity(&author, placed);
    let state = with_fields(&[("step", ScriptValue::Int(50))]);
    attach(&mut author, on, STATE, state);
    let mistaken = capture_save(&author, AssetUUID::new(), &SceneRecord::default(), &library)
        .expect("saves")
        .sheet
        .drawn;
    assert!(
        mistaken.declared.iter().any(|one| one.name == STATE),
        "premise: it holds one"
    );

    for (which, level) in [
        ("a sound level", &level),
        ("one holding a state", &mistaken),
    ] {
        let (loaded, composed, applied) = load(level, &game, &library, scripts(&next));
        for (guard, step) in [(placed, 2.0), (copy, 3.0)] {
            let of = |name| field_of(&loaded, entity(&loaded, guard), STATE, name);
            assert_eq!(of("step"), Some(ScriptValue::Float(step)), "{which}");
            let endless = Some(ScriptValue::Float(f32::INFINITY));
            assert_eq!(of("timer"), endless, "{which}");
            assert_eq!(of("fresh"), Some(ScriptValue::Int(4)), "{which}");
        }
        let said: Vec<ReportEntry> = composed.into_iter().chain(applied).collect();
        for guard in [placed, copy] {
            let dropped = |entry: &&ReportEntry| {
                entry.entity == Some(guard)
                    && entry.component.as_deref() == Some(STATE)
                    && (entry.path.as_str(), &entry.kind) == ("former", &ReportKind::Dropped)
            };
            assert_eq!(said.iter().filter(dropped).count(), 1, "{which}: {said:?}");
        }
    }
}

/// A reference to an entity names the same one whichever versions of the script meet: one
/// inside a stamp, one from the level to a copy made in play, and back. One to an entity the
/// level lost since names nothing.
#[test]
fn an_entity_reference_names_the_same_entity_across_versions() {
    let first = [an_entity("target")];
    let games = [int("hp", 10), an_entity("target")];
    let newest = [an_entity("target"), float("hp", 10.0), an_entity("ally")];
    let stamp = AssetUUID::new();
    let mut gate = declaring(&first);
    let root = guard(&mut gate, "Gate", &[]);
    let post = gate.spawn((Transform::identity(), Name::new("Post")));
    let on = entity(&gate, root);
    assert!(gate.set_parent(post, Some(on)));
    set(&mut gate, root, "target", ScriptValue::Entity(post));
    let post = gate.mark_authored(post).expect("authored");
    let gate = capture_world(&gate).expect("captures");
    assert_eq!(gate.entities[0], root, "premise: its root comes first");
    let library = Library::default().with(stamp, gate);

    let mut author = declaring(&first);
    let [door, crate_] = ["Door", "Crate"].map(|name| {
        let made = author.spawn((Transform::identity(), Name::new(name)));
        author.mark_authored(made).expect("authored")
    });
    let to = |world: &World, target| ScriptValue::Entity(entity(world, target));
    let at_door = to(&author, door);
    let [placed, untouched, bereft] = ["Placed", "Untouched", "Bereft"]
        .map(|name| guard(&mut author, name, &[("target", at_door.clone())]));
    let level = capture_world(&author).expect("captures");

    let mut playing = opened(&level, &games);
    let copy = lay_in_play(&mut playing, stamp, &library);
    let turned = lay_in_play(&mut playing, stamp, &library);
    let post_of = |copy| PersistentId::within(copy, post);
    for (guard, target) in [(placed, post_of(copy)), (turned, door), (bereft, crate_)] {
        let target = to(&playing, target);
        set(&mut playing, guard, "target", target);
    }
    let game = saved(&playing, &level, &library);

    for (stamps_again, level_again) in [(false, false), (true, false), (false, true), (true, true)]
    {
        let mut library = library.clone();
        if stamps_again {
            let again = opened(&library.stamp(stamp).expect("known"), &newest);
            library = library.with(stamp, capture_world(&again).expect("captures"));
        }
        let mut level = level.clone();
        if level_again {
            let mut again = opened(&level, &newest);
            let gone = entity(&again, crate_);
            assert!(again.despawn(gone));
            level = capture_world(&again).expect("captures");
        }
        for (name, encoding) in every_encoding() {
            let context = format!("{name}, stamp again {stamps_again}, level {level_again}");
            let file = write_save_file(&game, encoding).expect("writes");
            let game = read_save_file(&file).expect("reads");
            let (loaded, _, _) = load(&level, &game, &library, declaring(&newest));
            for (guard, target) in [
                (placed, post_of(copy)),
                (untouched, door),
                (copy, post_of(copy)),
                (turned, door),
            ] {
                let named = entity_field(&loaded, entity(&loaded, guard), GUARD, "target");
                assert_eq!(named, entity(&loaded, target), "{context}: {guard:?}");
            }
            let named = entity_field(&loaded, entity(&loaded, bereft), GUARD, "target");
            let expected = match level_again {
                true => loaded.nowhere_entity(),
                false => Some(entity(&loaded, crate_)),
            };
            assert_eq!(Some(named), expected, "{context}: the crate");
        }
    }
}

/// An asset a field names is kept where the versions agree on its kind. Where the script
/// turned the field to another kind, what play put there is kept, and the assets of the
/// former kind are not taken for ones of the new.
#[test]
fn an_asset_reference_is_kept_by_its_kind_across_versions() {
    let first = [
        an_asset("skin", kinds::MATERIAL),
        an_asset("look", kinds::MESH),
    ];
    let today = [
        an_asset("look", kinds::SOUND),
        int("hp", 10),
        an_asset("skin", kinds::MATERIAL),
    ];
    let (iron, wood) = (
        asset("iron", kinds::MATERIAL),
        asset("wood", kinds::MATERIAL),
    );
    let (hull, horn) = (asset("hull", kinds::MESH), asset("horn", kinds::SOUND));
    let former = [("skin", iron.clone()), ("look", hull)];
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, stamp_of(&first, &former));
    let mut author = declaring(&first);
    let placed = guard(&mut author, "Placed", &former);
    let untouched = guard(&mut author, "Untouched", &former);
    let level = capture_world(&author).expect("captures");
    let mut playing = opened(&level, &today);
    let copy = lay_in_play(&mut playing, stamp, &library);
    let left = lay_in_play(&mut playing, stamp, &library);
    for guard in [placed, copy] {
        set(&mut playing, guard, "look", horn.clone());
        set(&mut playing, guard, "skin", wood.clone());
    }
    let game = saved(&playing, &level, &library);

    for (name, encoding) in every_encoding() {
        let file = write_save_file(&game, encoding).expect("writes");
        let game = read_save_file(&file).expect("reads");
        let (loaded, composed, applied) = load(&level, &game, &library, declaring(&today));
        for (guard, skin, look) in [
            (placed, &wood, horn.clone()),
            (copy, &wood, horn.clone()),
            (untouched, &iron, ScriptValue::Null),
            (left, &iron, ScriptValue::Null),
        ] {
            let context = format!("{name}: {guard:?}, {composed:?}, {applied:?}");
            assert_eq!(
                held(&loaded, guard, "skin").as_ref(),
                Some(skin),
                "{context}"
            );
            assert_eq!(held(&loaded, guard, "look"), Some(look), "{context}");
        }
    }
}

/// Copies of two stamps whose field names assets of two kinds, opened by a script that
/// takes one of them: its asset is there, and the other is dropped, said once.
#[test]
fn of_two_kinds_of_asset_the_world_keeps_its_own() {
    let (mesh, sound) = (
        an_asset("look", kinds::MESH),
        an_asset("look", kinds::SOUND),
    );
    let (hull, horn) = (asset("hull", kinds::MESH), asset("horn", kinds::SOUND));
    let (older, newer) = (AssetUUID::new(), AssetUUID::new());
    let library = Library::default()
        .with(
            older,
            stamp_of(std::slice::from_ref(&mesh), &[("look", hull)]),
        )
        .with(
            newer,
            stamp_of(std::slice::from_ref(&sound), &[("look", horn.clone())]),
        );
    for (which, order) in [("last", [older, newer]), ("first", [newer, older])] {
        let context = format!("the sound {which}");
        let mut playing = declaring(std::slice::from_ref(&sound));
        let copies = order.map(|stamp| (stamp, lay_in_play(&mut playing, stamp, &library)));
        let level = SceneRecord::default();
        let game = saved(&playing, &level, &library);

        let scripts = declaring(std::slice::from_ref(&sound));
        let (loaded, composed, applied) = load(&level, &game, &library, scripts);

        let said: Vec<ReportEntry> = composed.into_iter().chain(applied).collect();
        let mut dropped = Vec::new();
        for (stamp, copy) in copies {
            let look = match stamp == newer {
                true => horn.clone(),
                false => {
                    dropped.push(about(copy, "look", ReportKind::Dropped));
                    ScriptValue::Null
                }
            };
            assert_eq!(
                held(&loaded, copy, "look"),
                Some(look),
                "{context}: {said:?}"
            );
        }
        assert_said(&said, &dropped, &context);
    }
}

/// A value its own file's declaration refuses is damage, wherever it stands: the field takes
/// its default, or the level's value where the damage is the game's change, and it is said
/// dropped by the composition alone.
#[test]
fn a_damaged_value_is_said_dropped_once() {
    let first = [int("hp", 10)];
    let today = [int("hp", 10), int("mana", 1)];
    let hp = |hp| [("hp", ScriptValue::Int(hp))];
    let stamp = AssetUUID::new();
    let stamped = stamp_of(&first, &hp(8));
    let in_stamp = stamped.entities[0];
    let sound = Library::default().with(stamp, stamped.clone());
    let mut author = declaring(&first);
    let placed = guard(&mut author, "Placed", &hp(7));
    let untouched = guard(&mut author, "Untouched", &hp(6));
    let door = author.spawn((Transform::identity(), Name::new("Door")));
    let door = author.mark_authored(door).expect("authored");
    let level = capture_world(&author).expect("captures");

    for games in [&first[..], &today[..]] {
        let mut playing = opened(&level, games);
        set(&mut playing, placed, "hp", ScriptValue::Int(3));
        let on = entity(&playing, door);
        attach(&mut playing, on, GUARD, with_fields(&hp(4)));
        let made = guard(&mut playing, "Made", &hp(5));
        let copy = lay_in_play(&mut playing, stamp, &sound);
        let mut game = saved(&playing, &level, &sound);

        let (mut level, mut stamped) = (level.clone(), stamped.clone());
        let wrong = || ScriptValue::Str("many".to_owned());
        damage(&mut level, untouched, "hp", wrong());
        damage(&mut stamped, in_stamp, "hp", wrong());
        damage(&mut game.sheet.added, door, "hp", wrong());
        damage(&mut game.sheet.drawn, made, "hp", wrong());
        let columns = &mut game.sheet.traits;
        let column = columns.iter_mut().find(|column| column.component == GUARD);
        column.expect("`hp` was changed").values = vec![written(wrong())];
        let library = Library::default().with(stamp, stamped);

        let (loaded, composed, applied) = load(&level, &game, &library, declaring(games));

        let context = format!("{} fields", games.len());
        for (guard, hp) in [
            (placed, 7),
            (untouched, 10),
            (door, 10),
            (made, 10),
            (copy, 10),
        ] {
            let hp = Some(ScriptValue::Int(hp));
            assert_eq!(held(&loaded, guard, "hp"), hp, "{context}: {composed:?}");
        }
        let dropped = [placed, untouched, door, made, copy];
        let dropped = dropped.map(|guard| about(guard, "hp", ReportKind::Dropped));
        assert_said(&composed, &dropped, &context);
        let again = applied
            .iter()
            .find(|entry| entry.kind == ReportKind::Dropped);
        assert_eq!(again, None, "{context}: said by the composition already");
    }
}
