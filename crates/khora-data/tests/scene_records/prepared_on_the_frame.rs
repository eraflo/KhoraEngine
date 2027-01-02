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

//! Loads prepared with the world, then committed after its components changed.
//!
//! Each adds nothing, says so and gives its ids back, whatever changed; prepared again, it
//! lands. So does one committed into another world.

use khora_core::script::ScriptValue;
use khora_data::ecs::{
    Component, ComponentKey, ComponentProvenance, FieldKind, PackedField, PackedLayout,
    SemanticDomain, Transform,
};
use khora_data::scene::record::ReportKind;
use khora_data::scene::{prepare, prepare_game, LoadFailure, Prepared};

use super::declared_components::{
    assert_same_declared, declare, declare_both, declared_fields, declared_world, field,
    mood_fields,
};
use super::failures::{fingerprint, occupied_world};
use super::*;

/// A Rust component no file holds.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Unrelated(i32);
impl Component for Unrelated {}

/// How a record is prepared: as a scene, or as a game.
type Preparer = fn(&mut World, &SceneRecord) -> Result<Prepared, LoadFailure>;

/// The ways to prepare a record, each named.
const PREPARERS: [(&str, Preparer); 2] = [("scene", prepare), ("game", prepare_game)];

/// Returns what the world of the tests' declared components holds.
fn declared_record() -> SceneRecord {
    capture_world(&declared_world().world).expect("captures")
}

/// Asserts `applied` brought nothing in and its report ends with `NotLoaded`.
fn assert_not_loaded(applied: &Applied, case: &str) {
    assert!(
        applied.entities.is_empty(),
        "{case}: {:?}",
        applied.entities
    );
    assert!(
        matches!(
            applied.report.entries.last().map(|entry| &entry.kind),
            Some(ReportKind::NotLoaded { .. })
        ),
        "{case}: {:?}",
        applied.report.entries
    );
}

/// `Health` as another script declares it: one field the file's has not.
fn armour() -> Vec<PackedField> {
    vec![field("armour", FieldKind::Float, ScriptValue::Float(1.5))]
}

/// `Health` relaid out by a reload: `current` kept, a new `shield`, the
/// file's other fields gone.
fn relaid_health() -> Vec<PackedField> {
    vec![
        field("current", FieldKind::Int, ScriptValue::Int(100)),
        field("shield", FieldKind::Int, ScriptValue::Int(5)),
    ]
}

/// A change of a world's components, by the component `Health` it declares.
type Change = fn(&mut World);

/// Every way a world's components change, each named.
fn every_change() -> [(&'static str, Change); 5] {
    fn health(world: &World) -> ComponentKey {
        world.components().key_named("Health").expect("declared")
    }
    [
        ("another component declared", |world| {
            declare(world, "Armour", SemanticDomain::Physics, armour());
        }),
        ("a Rust component registered", |world| {
            world.register_component::<Unrelated>(SemanticDomain::Script);
        }),
        ("fields relaid out", |world| {
            let layout = PackedLayout::new(relaid_health()).expect("a layout");
            let relaid = world.relayout(health(world), layout);
            relaid.expect("`Health` is relaid out");
        }),
        ("a domain moved", |world| {
            let moved = world.move_component_domain(health(world), SemanticDomain::Script);
            moved.expect("`Health` moves");
        }),
        ("a provenance changed", |world| {
            let key = health(world);
            let set = world.set_provenance(key, ComponentProvenance::Runtime, true);
            set.expect("`Health` becomes runtime state");
        }),
    ]
}

/// **A load whose world's components changed since it was prepared adds nothing**, whatever the
/// change; prepared again, it lands as it does in a world made so.
#[test]
fn a_load_prepared_before_any_change_adds_nothing_then_lands_prepared_again() {
    let record = declared_record();
    for (kind, prepare_load) in PREPARERS {
        for (change, make) in every_change() {
            let case = format!("{kind}, {change}");
            let mut world = World::new();
            declare_both(&mut world);
            let stale = prepare_load(&mut world, &record).expect("prepares");
            make(&mut world);
            assert!(!stale.is_current(&world), "{case}");
            let before = fingerprint(&world);

            assert_not_loaded(&stale.commit(&mut world, Identity::Keep), &case);

            assert_eq!(fingerprint(&world), before, "{case}: the world changed");
            let mut current = World::new();
            declare_both(&mut current);
            make(&mut current);
            let [again, expected] = [&mut world, &mut current].map(|world| {
                let prepared = prepare_load(world, &record).expect("prepares again");
                prepared.commit(world, Identity::Keep)
            });
            assert_eq!(again.entities.len(), 4, "{case}: {:?}", again.report);
            assert_eq!(again.report, expected.report, "{case}");
            assert_same_declared(&current, &world, &case);
        }
    }
}

/// **A stale load registers nothing its file declares**: one declared since under the name of
/// a component of the file's keeps its own fields.
#[test]
fn a_stale_load_registers_none_of_its_files_components() {
    let record = declared_record();
    for (case, prepare_load) in PREPARERS {
        let mut world = occupied_world();
        let stale = prepare_load(&mut world, &record).expect("prepares");
        declare(&mut world, "Health", SemanticDomain::Physics, armour());

        assert_not_loaded(&stale.commit(&mut world, Identity::Keep), case);

        assert_eq!(declared_fields(&world, "Health"), Some(armour()), "{case}");
        assert_eq!(world.components().key_named("Mood"), None, "{case}");
    }
}

/// **Stale loads give back every id.** A
/// hundred stale loads of four entities each hold four hundred ids; once
/// committed and refused, four hundred spawns reuse those slots rather than
/// grow the store past them.
#[test]
fn stale_loads_give_back_every_id() {
    let record = declared_record();
    for (case, prepare_load) in PREPARERS {
        let mut world = World::new();
        let stale: Vec<Prepared> = (0..100)
            .map(|_| prepare_load(&mut world, &record).expect("prepares"))
            .collect();
        world.register_component::<Unrelated>(SemanticDomain::Script);
        for load in stale {
            assert_not_loaded(&load.commit(&mut world, Identity::Keep), case);
        }
        world.release_unspent();

        let highest = (0..400)
            .map(|_| world.spawn(Transform::identity()).index)
            .max();
        assert!(
            highest < Some(420),
            "{case}: the stale loads kept their ids: {highest:?}"
        );
    }
}

/// **A stale load committed into another world adds nothing there**: a load is
/// for the world whose reserver holds its ids, stale or not.
#[test]
fn a_stale_load_committed_into_another_world_adds_nothing() {
    let record = declared_record();
    for (case, prepare_load) in PREPARERS {
        let mut prepared_in = World::new();
        let stale = prepare_load(&mut prepared_in, &record).expect("prepares");
        declare(
            &mut prepared_in,
            "Unrelated",
            SemanticDomain::Script,
            mood_fields(),
        );
        let mut other = occupied_world();
        let before = fingerprint(&other);

        let applied = stale.commit(&mut other, Identity::Keep);

        assert_not_loaded(&applied, case);
        assert_eq!(
            fingerprint(&other),
            before,
            "{case}: the other world changed"
        );
        assert_eq!(other.components().key_named("Health"), None, "{case}");
    }
}
