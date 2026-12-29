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

//! Components declared while the engine runs, in a load prepared off the frame: registered as
//! it lands, laid out otherwise since it was read, or kept in another domain than the file's.

use khora_core::script::ScriptValue;
use khora_data::ecs::{
    FieldKind, Name, PackedField, PackedLayout, RigidBody, SemanticDomain, Transform,
};
use khora_data::scene::{prepare_with, Prepared};

use super::declared_components::{
    assert_same_declared, attach, declare, declare_both, declared_fields, declared_world,
    domain_of, field, field_of, health_fields, mood_fields, with_fields,
};
use super::landed_identities::both_ways;
use super::pages::pages_to_compact;
use super::*;

/// Prepares `record` for `world` without it.
fn prepared(world: &World, record: &SceneRecord) -> Prepared {
    let (catalog, hold) = (world.load_catalog(), world.hold_reservations());
    prepare_with(&catalog, hold, record.clone()).expect("prepares")
}

#[test]
fn a_load_that_registers_a_declaration_lands_whole() {
    let source = declared_world().world;
    let record = capture_world(&source).expect("captures");
    let mut world = World::new();
    let generation = world.components().generation();

    let load = prepared(&world, &record);
    for name in ["Health", "Mood"] {
        assert_eq!(world.components().key_named(name), None, "read, not landed");
    }
    assert_eq!(world.components().generation(), generation);
    let applied = load.commit(&mut world, Identity::Keep);

    assert!(applied.report.is_clean(), "{:?}", applied.report);
    assert_eq!(declared_fields(&world, "Health"), Some(health_fields()));
    assert_eq!(declared_fields(&world, "Mood"), Some(mood_fields()));
    assert_eq!(domain_of(&world, "Health"), Some(SemanticDomain::Physics));
    assert_eq!(domain_of(&world, "Mood"), Some(SemanticDomain::Script));
    assert_same_world(&source, &world, "registering");
    assert_same_declared(&source, &world, "registering");
    assert_eq!(pages_to_compact(&mut world), 0, "no dead row is left");
}

/// `Health` laid out otherwise: a field first that the file has not, two of its own kept.
fn relaid_health() -> Vec<PackedField> {
    vec![
        field("shield", FieldKind::Int, ScriptValue::Int(5)),
        field("label", FieldKind::Value, ScriptValue::Str(String::new())),
        field("current", FieldKind::Int, ScriptValue::Int(100)),
    ]
}

/// Lays `Health` out with `fields`.
fn relay_health(world: &mut World, fields: Vec<PackedField>) {
    let key = world.components().key_named("Health").expect("declared");
    let layout = PackedLayout::new(fields).expect("a layout");
    world.relayout(key, layout).expect("`Health` is relaid out");
}

#[test]
fn a_load_whose_components_changed_since_lands_against_them() {
    let source = declared_world();
    let record = capture_world(&source.world).expect("captures");
    let mut expected = World::new();
    declare_both(&mut expected);
    relay_health(&mut expected, relaid_health());
    let reported = apply(&mut expected, &record, Identity::Keep).expect("loads");

    let mut world = World::new();
    declare_both(&mut world);
    let there = world.spawn((Transform::identity(), Name::new("there")));
    let load = prepared(&world, &record);
    relay_health(&mut world, relaid_health());
    let applied = load.commit(&mut world, Identity::Keep);

    assert_eq!(applied.report, reported.report, "what was adapted is said");
    assert_eq!(applied.entities.len(), 4);
    assert_eq!(world.entity_count(), 5, "no entity landed twice");
    let twin = |entity: EntityId| {
        let id = source.world.persistent_id(entity).expect("alive");
        world.entity_with_id(id).expect("landed")
    };
    let health = |entity: EntityId, name: &str| field_of(&world, twin(entity), "Health", name);
    let guard = ScriptValue::Str("guard".into());
    assert_eq!(health(source.a, "current"), Some(ScriptValue::Int(40)));
    assert_eq!(health(source.a, "label"), Some(guard));
    assert_eq!(health(source.a, "shield"), Some(ScriptValue::Int(5)));
    assert_eq!(health(source.c, "current"), Some(ScriptValue::Int(100)));
    assert_eq!(health(source.b, "current"), None);
    assert_eq!(health(source.a, "max"), None, "a field that is gone");
    assert!(world.despawn(there));
    assert_same_declared(&expected, &world, "relaid out");
}

/// Laid out one way and the other, fifty times.
#[test]
fn loads_whose_components_changed_since_lose_no_id() {
    let record = capture_world(&declared_world().world).expect("captures");
    let mut world = World::new();
    declare_both(&mut world);
    for round in 0..50 {
        let load = prepared(&world, &record);
        let fields = if round % 2 == 0 {
            relaid_health()
        } else {
            health_fields()
        };
        relay_health(&mut world, fields);
        let applied = load.commit(&mut world, Identity::Keep);
        assert_eq!(applied.entities.len(), 4, "round {round}");
        assert_eq!(world.entity_count(), 4, "round {round}");
        for (_, entity) in applied.entities {
            assert!(world.despawn(entity), "round {round}");
        }
        world.release_unspent();
    }
    let next = world.spawn(Transform::identity());
    assert!(next.index < 16, "two hundred landed, then {next:?}");
}

/// Among other components of either domain, or alone.
#[test]
fn a_component_kept_in_another_domain_lands_there() {
    let mut source = declared_world();
    let body = RigidBody::default();
    source.world.add_component(source.a, body).expect("new");
    let alone = source.world.spawn(());
    let whom = ScriptValue::Entity(source.b);
    let fields = with_fields(&[("current", ScriptValue::Int(12)), ("target", whom)]);
    attach(&mut source.world, alone, "Health", fields);
    source.world.mark_authored(alone).expect("alive");
    let record = capture_world(&source.world).expect("captures");

    for (case, prepared) in both_ways() {
        let mut world = World::new();
        declare_both(&mut world);
        let key = world.components().key_named("Health").expect("declared");
        let moved = world.move_component_domain(key, SemanticDomain::Script);
        moved.expect("`Health` moves");

        let load = prepared(&mut world, &record);
        let applied = load.commit(&mut world, Identity::Keep);

        assert!(applied.report.is_clean(), "{case}: {:?}", applied.report);
        assert_eq!(domain_of(&world, "Health"), Some(SemanticDomain::Script));
        assert_same_world(&source.world, &world, case);
        assert_same_declared(&source.world, &world, case);
        let id = source.world.persistent_id(alone).expect("alive");
        let twin = world.entity_with_id(id).expect("landed");
        let current = field_of(&world, twin, "Health", "current");
        assert_eq!(current, Some(ScriptValue::Int(12)), "{case}");
        let dead = pages_to_compact(&mut world);
        assert_eq!(dead, 0, "{case}: each row is made where it stays");
        assert_same_declared(&source.world, &world, case);
    }
}

/// A component declared in another domain than the file's before anything was loaded.
#[test]
fn a_component_declared_in_another_domain_lands_beside_the_worlds_own() {
    let record = capture_world(&declared_world().world).expect("captures");
    let mut world = World::new();
    declare(
        &mut world,
        "Health",
        SemanticDomain::Script,
        health_fields(),
    );
    declare(&mut world, "Mood", SemanticDomain::Script, mood_fields());
    let there = world.spawn(());
    let fields = with_fields(&[("current", ScriptValue::Int(7))]);
    attach(&mut world, there, "Health", fields);

    let load = prepared(&world, &record);
    let applied = load.commit(&mut world, Identity::Keep);

    assert_eq!(applied.entities.len(), 4);
    let current = field_of(&world, there, "Health", "current");
    assert_eq!(current, Some(ScriptValue::Int(7)), "the one there");
    let health = world.components().key_named("Health").expect("declared");
    let holding = world.iter_entities();
    let holding = holding.filter(|entity| world.row(*entity, health).is_some());
    assert_eq!(holding.count(), 3);
}
