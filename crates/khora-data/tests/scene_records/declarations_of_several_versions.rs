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

//! A level and stamps saved under different versions of one script: whichever
//! declares its component, each value loads as it was.

use khora_core::asset::AssetUUID;
use khora_core::script::ScriptValue;
use khora_data::ecs::{FieldKind, Name, SemanticDomain, Transform};
use khora_data::scene::record::ReportEntry;
use khora_data::scene::{
    capture_save, compose_reporting, expand, lay_stamp, lay_stamp_at, prepare_game, StampSource,
};

use super::declared_components::{attach, declare, field, fields_of, set_field, with_fields};
use super::stamp_sample::{entity, id, save, Library};
use super::*;

const GUARD: &str = "Guard";

/// What `Guard` declares: `power` at first, then `hp` in its place, then `mana` beside it.
const FIRST: &[(&str, i64)] = &[("power", 5)];
const SECOND: &[(&str, i64)] = &[("hp", 10)];
const TODAY: &[(&str, i64)] = &[("hp", 10), ("mana", 1)];

/// A world whose scripts declare `Guard` with `fields`, each with its default.
fn declaring(fields: &[(&str, i64)]) -> World {
    let mut world = World::new();
    let fields = fields
        .iter()
        .map(|(name, default)| field(name, FieldKind::Int, ScriptValue::Int(*default)));
    declare(&mut world, GUARD, SemanticDomain::Script, fields.collect());
    world
}

/// Gives `world` one authored entity named `name`, its `Guard` holding `values`.
fn guard(world: &mut World, name: &str, values: &[(&str, i64)]) -> EntityId {
    let guard = world.spawn((Transform::identity(), Name::new(name)));
    let values: Vec<_> = values
        .iter()
        .map(|(name, value)| (*name, ScriptValue::Int(*value)))
        .collect();
    attach(world, guard, GUARD, with_fields(&values));
    world.mark_authored(guard).expect("authored");
    guard
}

/// A record of one guard holding `values`, saved while `Guard` declared `fields`.
fn saved_under(fields: &[(&str, i64)], values: &[(&str, i64)]) -> SceneRecord {
    let mut world = declaring(fields);
    guard(&mut world, "Guard", values);
    capture_world(&world).expect("captures")
}

/// `record` opened under today's declaration.
fn opened_today(record: &SceneRecord) -> World {
    let mut world = declaring(TODAY);
    apply(&mut world, record, Identity::Keep).expect("the record opens");
    world
}

/// Lays `stamp` in `world` as a script does while the game runs.
fn lay_in_play(world: &mut World, stamp: AssetUUID, stamps: &dyn StampSource) {
    let root = world.reserver().reserve();
    lay_stamp_at(world, root, stamp, stamps).expect("the stamp is laid");
}

/// Asserts `playing`, started from `level`, comes back from a save over that same level.
#[track_caller]
fn assert_saved_whole(playing: &World, level: &SceneRecord, stamps: &dyn StampSource) {
    let save = capture_save(playing, AssetUUID::new(), level, stamps).expect("the game saves");
    let (record, report): (_, Vec<ReportEntry>) =
        compose_reporting(level, &save, stamps).expect("composes");
    let mut loaded = declaring(TODAY);
    prepare_game(&mut loaded, &record)
        .expect("the game loads")
        .commit(&mut loaded, Identity::Keep);
    for each in playing.iter_entities() {
        assert_eq!(
            fields_of(&loaded, entity(&loaded, id(playing, each)), GUARD),
            fields_of(playing, each, GUARD),
            "{each:?}; reported: {report:?}"
        );
    }
}

/// The author's guard nobody touched keeps its `hp`, although the stamp of a
/// copy made in play was saved before `hp` was declared.
#[test]
fn a_copy_of_an_older_stamp_leaves_the_guards_of_the_level_alone() {
    let stamp = AssetUUID::new();
    let library = Library::default().with(stamp, saved_under(FIRST, &[]));
    let level = saved_under(SECOND, &[("hp", 7)]);
    let mut playing = opened_today(&level);
    lay_in_play(&mut playing, stamp, &library);
    assert_saved_whole(&playing, &level, &library);
}

/// Copies of two stamps made in play, one saved before `mana` was declared and one
/// after, each keep their stamp's values, whichever was made first.
#[test]
fn copies_of_stamps_of_two_versions_keep_what_each_stamp_holds() {
    let (older, newer) = (AssetUUID::new(), AssetUUID::new());
    let library = Library::default()
        .with(older, saved_under(SECOND, &[("hp", 7)]))
        .with(newer, saved_under(TODAY, &[("hp", 8), ("mana", 99)]));
    for order in [[older, newer], [newer, older]] {
        let mut playing = declaring(TODAY);
        for stamp in order {
            lay_in_play(&mut playing, stamp, &library);
        }
        assert_saved_whole(&playing, &SceneRecord::default(), &library);
    }
}

/// A stamp saved after its level gives its imprint a `mana` the level's file does
/// not declare: a game that changed nothing loads it all the same.
#[test]
fn a_save_keeps_what_a_stamp_newer_than_the_level_gives() {
    let stamp = AssetUUID::new();
    let before = saved_under(SECOND, &[("hp", 8)]);
    let library = Library::default().with(stamp, before.clone());
    let mut authored = declaring(SECOND);
    guard(&mut authored, "Placed", &[("hp", 7)]);
    lay_stamp(&mut authored, stamp, &library).expect("the stamp is laid");
    let scene = save(&authored, &library);

    let library = library.with(stamp, with_mana(&before));
    let level = expand(&scene, &library).expect("expands");
    let playing = opened_today(&level);
    assert_saved_whole(&playing, &level, &library);
}

/// A stamp nested in one of an older version gives its own `mana` to every copy of
/// the outer one.
#[test]
fn a_stamp_nested_in_an_older_one_keeps_its_own_values() {
    let (inner, outer) = (AssetUUID::new(), AssetUUID::new());
    let before = saved_under(SECOND, &[("hp", 8)]);
    let library = Library::default().with(inner, before.clone());
    let mut gate = declaring(SECOND);
    let root = guard(&mut gate, "Gate", &[("hp", 7)]);
    let nested = lay_stamp(&mut gate, inner, &library).expect("the stamp is laid");
    gate.set_parent(nested, Some(root));
    let gate = save(&gate, &library);
    let library = library.with(inner, with_mana(&before)).with(outer, gate);

    let mut world = declaring(TODAY);
    lay_stamp(&mut world, outer, &library).expect("the outer stamp is laid");

    let nested = world
        .iter_entities()
        .find(|each| {
            world
                .get::<Name>(*each)
                .is_some_and(|name| name.as_str() == "Guard")
        })
        .expect("the nested guard is there");
    let expected = [("hp", ScriptValue::Int(8)), ("mana", ScriptValue::Int(99))];
    let expected = expected.map(|(name, value)| (name.into(), value)).to_vec();
    assert_eq!(fields_of(&world, nested, GUARD), Some(expected));
}

/// `record`, of one guard, saved again today with a `mana` of 99.
fn with_mana(record: &SceneRecord) -> SceneRecord {
    let mut world = opened_today(record);
    let guard = world.iter_entities().next().expect("a guard");
    set_field(&mut world, guard, GUARD, "mana", ScriptValue::Int(99));
    capture_world(&world).expect("captures")
}
