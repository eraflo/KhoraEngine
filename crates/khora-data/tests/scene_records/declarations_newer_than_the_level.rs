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

//! A script component that gained or retyped a field since its level, or its
//! stamp, was saved: what the game wrote in that field is kept.

use khora_core::asset::AssetUUID;
use khora_core::script::ScriptValue;
use khora_data::ecs::{FieldKind, Name, PackedField, SemanticDomain, Transform};
use khora_data::scene::record::{ReportEntry, ReportKind};
use khora_data::scene::{
    capture_save, compose_reporting, expand_reporting, lay_stamp, lay_stamp_at, prepare_game,
    read_save_file, write_save_file, NoStamps, SaveRecord, Sheet,
};

use super::declared_components::{attach, declare, field, fields_of, set_field, with_fields};
use super::stamp_sample::{entity, id, save, Library};
use super::*;

const GUARD: &str = "Guard";

/// A world whose scripts declare `Guard` with `fields`.
fn declaring(fields: Vec<PackedField>) -> World {
    let mut world = World::new();
    declare(&mut world, GUARD, SemanticDomain::Script, fields);
    world
}

/// `Guard` as the level's file declares it.
fn former() -> World {
    declaring(vec![field("hp", FieldKind::Int, ScriptValue::Int(10))])
}

/// `Guard` as the scripts declare it today: `hp` retyped, `mana` added.
fn today() -> World {
    declaring(vec![
        field("hp", FieldKind::Float, ScriptValue::Float(10.0)),
        field("mana", FieldKind::Int, ScriptValue::Int(1)),
    ])
}

/// A record of one guard saved under the former declaration, and its identity.
fn guard_saved_before() -> (SceneRecord, PersistentId) {
    let mut world = former();
    let guard = world.spawn((Transform::identity(), Name::new("Guard")));
    attach(
        &mut world,
        guard,
        GUARD,
        with_fields(&[("hp", ScriptValue::Int(7))]),
    );
    let id = world.mark_authored(guard).expect("authored");
    (capture_world(&world).expect("captures"), id)
}

/// Writes in `guard` what neither the former declaration nor a default holds.
fn play(world: &mut World, guard: EntityId) {
    set_field(world, guard, GUARD, "hp", ScriptValue::Float(2.5));
    set_field(world, guard, GUARD, "mana", ScriptValue::Int(99));
}

/// A guard of the level and one made in play load as the game left them, and
/// the load has nothing to say.
#[test]
fn a_save_keeps_what_play_wrote_in_a_field_the_level_never_declared() {
    let (level, placed) = guard_saved_before();
    let mut playing = today();
    apply(&mut playing, &level, Identity::Keep).expect("the level opens");
    let guard = entity(&playing, placed);
    play(&mut playing, guard);
    let made = playing.spawn(Name::new("Recruit"));
    attach(&mut playing, made, GUARD, with_fields(&[]));
    play(&mut playing, made);
    let made = id(&playing, made);

    let save = capture_save(&playing, AssetUUID::new(), &level, &NoStamps).expect("the game saves");
    let (record, report) = compose_reporting(&level, &save, &NoStamps).expect("composes");
    let mut loaded = today();
    prepare_game(&mut loaded, &record)
        .expect("the game loads")
        .commit(&mut loaded, Identity::Keep);

    for (which, guard) in [("placed by the level", placed), ("made in play", made)] {
        assert_eq!(
            fields_of(&loaded, entity(&loaded, guard), GUARD),
            fields_of(&playing, entity(&playing, guard), GUARD),
            "the guard {which}; reported: {report:?}"
        );
    }
    assert_eq!(report, [], "nothing changed since the save");
}

/// An imprint keeps the value given to a field its stamp's file never declared.
#[test]
fn an_imprint_keeps_what_was_set_in_a_field_its_stamp_never_declared() {
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, guard_saved_before().0);
    let mut edited = today();
    let root = lay_stamp(&mut edited, stamp, &library).expect("the stamp is laid");
    play(&mut edited, root);
    let imprint = id(&edited, root);

    let scene = save(&edited, &library);
    let (record, report) = expand_reporting(&scene, &library).expect("expands");
    let mut opened = today();
    apply(&mut opened, &record, Identity::Keep).expect("the scene opens");

    assert_eq!(
        fields_of(&opened, entity(&opened, imprint), GUARD),
        fields_of(&edited, root, GUARD),
        "reported: {report:?}"
    );
    assert_eq!(report, [], "the stamp did not change");
}

/// The components `sheet` says are declared again since its level.
fn declared_again(sheet: &Sheet) -> Vec<&str> {
    let names = sheet.redeclared.iter().map(|one| one.component.as_str());
    names.collect()
}

/// The game started from `level` under `scripts`, its guard `placed` changed by `edit`, saved.
fn saved_after(
    level: &SceneRecord,
    mut scripts: World,
    placed: PersistentId,
    edit: impl Fn(&mut World, EntityId),
) -> SaveRecord {
    apply(&mut scripts, level, Identity::Keep).expect("the level opens");
    let guard = entity(&scripts, placed);
    edit(&mut scripts, guard);
    capture_save(&scripts, AssetUUID::new(), level, &NoStamps).expect("the game saves")
}

/// The game of `save` over `level`, loaded under `scripts`, and all that was said of it.
fn loaded_over(
    level: &SceneRecord,
    save: &SaveRecord,
    mut scripts: World,
) -> (World, Vec<ReportEntry>) {
    let (record, mut report) = compose_reporting(level, save, &NoStamps).expect("composes");
    let applied = prepare_game(&mut scripts, &record)
        .expect("the game loads")
        .commit(&mut scripts, Identity::Keep);
    report.extend(applied.report.entries);
    (scripts, report)
}

/// `level` opened under `scripts`, changed by `edit`, and saved again.
fn resaved(level: &SceneRecord, mut scripts: World, edit: impl Fn(&mut World)) -> SceneRecord {
    apply(&mut scripts, level, Identity::Keep).expect("the level opens");
    edit(&mut scripts);
    capture_world(&scripts).expect("captures")
}

/// The value of `name` in the guard known as `guard`.
fn held(world: &World, guard: PersistentId, name: &str) -> Option<ScriptValue> {
    super::declared_components::field_of(world, entity(world, guard), GUARD, name)
}

/// `Guard` with one float field that starts at `default`.
fn aiming(default: f32) -> World {
    let default = ScriptValue::Float(default);
    declaring(vec![field("aim", FieldKind::Float, default)])
}

/// A sheet names the components declared again since its level, and those alone:
/// none under the same declaration, one whose default alone changed.
///
/// The level is read from each encoding, which spells a default in its own way.
#[test]
fn a_sheet_names_only_what_was_declared_again() {
    // A default no short decimal is exactly.
    let mut world = aiming(0.1);
    let guard = world.spawn(Name::new("Guard"));
    attach(&mut world, guard, GUARD, with_fields(&[]));
    let placed = world.mark_authored(guard).expect("authored");
    let level = capture_world(&world).expect("captures");
    let aim = |world: &mut World, guard| {
        set_field(world, guard, GUARD, "aim", ScriptValue::Float(3.5));
    };
    for (name, encoding) in every_encoding() {
        let level = through(&level, name, encoding);
        let same = saved_after(&level, aiming(0.1), placed, aim);
        assert_eq!(same.sheet.traits.len(), 1, "{name}: the game aimed");
        assert_eq!(declared_again(&same.sheet), [""; 0], "{name}");

        let other = saved_after(&level, aiming(0.2), placed, aim);
        assert_eq!(declared_again(&other.sheet), [GUARD], "{name}");
    }
}

/// A game written to a file and read back is laid over its level as it was in memory.
#[test]
fn a_component_declared_again_is_kept_by_every_encoding() {
    let (level, placed) = guard_saved_before();
    let save = saved_after(&level, today(), placed, play);
    assert_eq!(declared_again(&save.sheet), [GUARD]);
    for (name, encoding) in every_encoding() {
        let file = write_save_file(&save, encoding).unwrap_or_else(|e| panic!("{name}: {e}"));
        let read = read_save_file(&file).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(read.sheet.redeclared, save.sheet.redeclared, "{name}");
        let (loaded, report) = loaded_over(&level, &read, today());
        assert_eq!(held(&loaded, placed, "hp"), Some(ScriptValue::Float(2.5)));
        assert_eq!(held(&loaded, placed, "mana"), Some(ScriptValue::Int(99)));
        assert_eq!(report, [], "{name}");
    }
}

/// A level is one level in whichever encoding it is read: a game saved over its
/// text, as an author plays it, is loaded over its compact form, as it ships.
#[test]
fn a_level_in_another_encoding_is_declared_the_same() {
    let (level, placed) = guard_saved_before();
    for (saved_from, from) in every_encoding() {
        let save = saved_after(&through(&level, saved_from, from), today(), placed, play);
        for (loaded_from, to) in every_encoding() {
            let context = format!("saved over {saved_from}, loaded over {loaded_from}");
            let level = through(&level, loaded_from, to);
            let (loaded, report) = loaded_over(&level, &save, today());
            let mana = held(&loaded, placed, "mana");
            assert_eq!(mana, Some(ScriptValue::Int(99)), "{context}");
            assert_eq!(report, [], "{context}");
        }
    }
}

/// The level was saved again under scripts newer than the game's: they say what a guard is.
/// A field they removed is dropped, one they added is the level's, one they kept is the game's.
#[test]
fn a_level_saved_under_a_newer_declaration_wins() {
    let newest = || {
        declaring(vec![
            field("hp", FieldKind::Float, ScriptValue::Float(10.0)),
            field("armour", FieldKind::Int, ScriptValue::Int(5)),
        ])
    };
    let (level, placed) = guard_saved_before();
    let save = saved_after(&level, today(), placed, play);
    let level = resaved(&level, newest(), |world| {
        let guard = entity(world, placed);
        set_field(world, guard, GUARD, "armour", ScriptValue::Int(8));
    });

    let (loaded, report) = loaded_over(&level, &save, newest());

    assert_eq!(held(&loaded, placed, "hp"), Some(ScriptValue::Float(2.5)));
    assert_eq!(held(&loaded, placed, "armour"), Some(ScriptValue::Int(8)));
    assert_eq!(held(&loaded, placed, "mana"), None);
    let dropped = ReportEntry {
        entity: Some(placed),
        component: Some(GUARD.to_owned()),
        path: "mana".to_owned(),
        kind: ReportKind::Dropped,
    };
    assert_eq!(report, [dropped], "the level only gave `hp` its type");
}

/// The level was saved again under the game's own declaration: the two agree, and
/// the values are merged as ever.
#[test]
fn a_level_saved_under_the_games_declaration_merges_every_field() {
    let (level, placed) = guard_saved_before();
    let mana = |world: &mut World, guard| {
        set_field(world, guard, GUARD, "mana", ScriptValue::Int(99));
    };
    let save = saved_after(&level, today(), placed, mana);
    let level = resaved(&level, today(), |world| {
        let guard = entity(world, placed);
        set_field(world, guard, GUARD, "hp", ScriptValue::Float(8.5));
    });

    let (loaded, report) = loaded_over(&level, &save, today());

    assert_eq!(held(&loaded, placed, "hp"), Some(ScriptValue::Float(8.5)));
    assert_eq!(held(&loaded, placed, "mana"), Some(ScriptValue::Int(99)));
    assert_eq!(report, []);
}

/// The designer edited the level, its scripts still those of its last save:
/// their values stand, in the guards the game touched and in the others, beside
/// what play wrote in the field the level does not declare.
#[test]
fn a_level_edited_under_its_own_declaration_keeps_both_sides() {
    let mut world = former();
    let guards = [3, 4].map(|hp| {
        let guard = world.spawn(Name::new("Guard"));
        let hp = with_fields(&[("hp", ScriptValue::Int(hp))]);
        attach(&mut world, guard, GUARD, hp);
        world.mark_authored(guard).expect("authored")
    });
    let level = capture_world(&world).expect("captures");
    let [played, left] = guards;
    let save = saved_after(&level, today(), played, |world, guard| {
        set_field(world, guard, GUARD, "mana", ScriptValue::Int(99));
    });
    let level = resaved(&level, former(), |world| {
        for (guard, hp) in [(played, 30), (left, 40)] {
            let guard = entity(world, guard);
            set_field(world, guard, GUARD, "hp", ScriptValue::Int(hp));
        }
    });

    let (loaded, report) = loaded_over(&level, &save, today());

    for (guard, hp, mana) in [(played, 30.0, 99), (left, 40.0, 1)] {
        assert_eq!(held(&loaded, guard, "hp"), Some(ScriptValue::Float(hp)));
        assert_eq!(held(&loaded, guard, "mana"), Some(ScriptValue::Int(mana)));
    }
    assert_eq!(report, [], "no one disagreed");
}

/// Two copies of one old stamp, one of them changed under today's scripts,
/// laid before the other or after it: each is a guard as today's scripts know it.
#[test]
fn an_edited_copy_and_an_untouched_one_are_read_alike() {
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, guard_saved_before().0);
    for edited in 0..2 {
        let mut world = today();
        let copies = [(); 2].map(|()| {
            let root = world.reserver().reserve();
            lay_stamp_at(&mut world, root, stamp, &library).expect("the stamp is laid");
            root
        });
        play(&mut world, copies[edited]);
        let copies = copies.map(|copy| id(&world, copy));

        let level = SceneRecord::default();
        let game = capture_save(&world, AssetUUID::new(), &level, &library).expect("saves");
        let scene = save(&world, &library);
        for (what, imprints) in [("a scene", &scene.imprints), ("a game", &game.imprints)] {
            assert_eq!(imprints.len(), 2, "{what}");
            for imprint in imprints {
                let is_edited = imprint.root == copies[edited];
                let expected: &[&str] = if is_edited { &[GUARD] } else { &[] };
                assert_eq!(declared_again(&imprint.sheet), expected, "{what}");
            }
        }

        let scene = expand_reporting(&scene, &library).expect("the scene expands");
        let game = compose_reporting(&level, &game, &library).expect("the game composes");
        for (what, (record, report)) in [("a scene", scene), ("a game", game)] {
            let context = format!("{what}, copy {edited} edited");
            assert_eq!(report, [], "{context}");
            let mut opened = today();
            apply(&mut opened, &record, Identity::Keep).expect("loads");
            for (at, copy) in copies.into_iter().enumerate() {
                let (hp, mana) = if at == edited { (2.5, 99) } else { (7.0, 1) };
                let hp = Some(ScriptValue::Float(hp));
                assert_eq!(held(&opened, copy, "hp"), hp, "{context}: copy {at}");
                let mana = Some(ScriptValue::Int(mana));
                assert_eq!(held(&opened, copy, "mana"), mana, "{context}: copy {at}");
            }
        }
    }
}
