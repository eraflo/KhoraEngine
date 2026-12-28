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

//! Components a script declares, and the entities their values name.

use khora_core::script::ScriptValue;

use super::*;
use crate::ecs::{
    ComponentProvenance, FieldKind, Name, PackedField, PackedLayout, RuntimeComponentDecl,
    SemanticDomain,
};
use crate::scene::sheet::tests::{at, edited, entry, level, place};

/// The component the tests declare: two numbers, and the entity it guards.
const GUARD: &str = "ReconciledGuard";

fn declare(world: &mut World) {
    let nowhere = world.nowhere_entity().expect("a world has one");
    let field = |name: &str, kind, default| PackedField {
        name: name.to_owned(),
        kind,
        default,
    };
    let fields = vec![
        field("plate", FieldKind::Int, ScriptValue::Int(0)),
        field("wear", FieldKind::Int, ScriptValue::Int(0)),
        field("ward", FieldKind::Entity, ScriptValue::Entity(nowhere)),
    ];
    world
        .register_runtime_component(RuntimeComponentDecl {
            name: GUARD.to_owned(),
            domain: SemanticDomain::Physics,
            provenance: ComponentProvenance::Authored,
            resumable: false,
            layout: PackedLayout::new(fields).expect("a valid layout"),
        })
        .expect("the name is free");
}

/// The slot of the field `name`.
fn slot(world: &World, name: &str) -> usize {
    let key = world.components().key_named(GUARD).expect("declared");
    let vtable = world.components().vtable(key).expect("declared");
    let layout = vtable.columns.packed().expect("a script's");
    layout.slot_of(name).expect("a field of it")
}

fn get(world: &World, n: u64, field: &str) -> ScriptValue {
    let key = world.components().key_named(GUARD).expect("declared");
    let row = world.row(at(world, n), key).expect("it guards");
    row.field(slot(world, field)).expect("a field of it")
}

fn set(world: &mut World, n: u64, field: &str, value: ScriptValue) {
    let key = world.components().key_named(GUARD).expect("declared");
    let slot = slot(world, field);
    let entity = at(world, n);
    let mut row = world.row_mut(entity, key).expect("it guards");
    row.set_field(slot, &value).expect("the value fits");
}

/// Gives entity `n` the component, its values the defaults.
fn give(world: &mut World, n: u64) {
    let key = world.components().key_named(GUARD).expect("declared");
    let entity = at(world, n);
    world
        .add_runtime_component(entity, key, &ScriptValue::Struct(Vec::new()))
        .expect("it had none");
}

/// A guard 1 and its ward 2.
fn guarded() -> SceneRecord {
    level(|world| {
        declare(world);
        place(world, 1, Name::new("guard"));
        let ward = place(world, 2, Name::new("ward"));
        give(world, 1);
        set(world, 1, "ward", ScriptValue::Entity(ward));
    })
}

#[test]
fn a_script_component_is_brought_field_by_field() {
    let from = guarded();
    let mut world = opened(&from);
    set(&mut world, 1, "wear", ScriptValue::Int(5));
    let to = edited(&from, |world| {
        set(world, 1, "plate", ScriptValue::Int(9));
        give(world, 2);
        set(world, 2, "plate", ScriptValue::Int(3));
    });

    let report = bring(&mut world, &from, &to);

    assert_eq!(get(&world, 1, "plate"), ScriptValue::Int(9));
    assert_eq!(get(&world, 1, "wear"), ScriptValue::Int(5));
    assert_eq!(get(&world, 2, "plate"), ScriptValue::Int(3));
    assert_eq!(disagreements(&report.entries), HashSet::new());

    let again = edited(&to, |world| set(world, 1, "wear", ScriptValue::Int(7)));
    let report = bring(&mut world, &to, &again);

    assert_eq!(get(&world, 1, "wear"), ScriptValue::Int(5));
    let both = entry(1, GUARD, "wear", ReportKind::BothChanged);
    assert_eq!(disagreements(&report.entries), HashSet::from([both]));
}

/// The record describes the component: the world has it from then on.
#[test]
fn a_script_component_new_to_the_world_is_declared() {
    let from = level(|world| {
        place(world, 1, Name::new("guard"));
    });
    let to = edited(&from, |world| {
        declare(world);
        give(world, 1);
        set(world, 1, "plate", ScriptValue::Int(4));
    });
    let mut world = opened(&from);
    assert!(world.components().key_named(GUARD).is_none());

    bring(&mut world, &from, &to);

    assert_eq!(get(&world, 1, "plate"), ScriptValue::Int(4));
    assert_is_a_load_of(&world, &to);
}

#[test]
fn a_reference_to_a_gained_entity_names_it() {
    let from = guarded();
    let to = edited(&from, |world| {
        let guard = at(world, 1);
        let gained = place(world, 3, Name::new("gained"));
        give(world, 3);
        set(world, 1, "ward", ScriptValue::Entity(gained));
        set(world, 3, "ward", ScriptValue::Entity(guard));
    });
    let mut world = opened(&from);

    bring(&mut world, &from, &to);

    let (guard, gained) = (at(&world, 1), at(&world, 3));
    assert_eq!(get(&world, 1, "ward"), ScriptValue::Entity(gained));
    assert_eq!(get(&world, 3, "ward"), ScriptValue::Entity(guard));
}

/// The record's reference to it, and one the world wrote, name no entity, nor
/// the one that takes the freed slot.
#[test]
fn a_reference_to_a_lost_entity_names_none() {
    let from = guarded();
    let to = edited(&from, |world| {
        let ward = at(world, 2);
        assert_eq!(world.despawn_subtree(ward), 1);
    });
    let mut world = opened(&from);
    let lost = at(&world, 2);
    place(&mut world, 30, Name::new("the world's"));
    give(&mut world, 30);
    set(&mut world, 30, "ward", ScriptValue::Entity(lost));

    bring(&mut world, &from, &to);
    assert!(!world.contains(lost));
    world.release_unspent();
    for _ in 0..8 {
        world.spawn(Name::new("later"));
    }

    for n in [1, 30] {
        let ScriptValue::Entity(named) = get(&world, n, "ward") else {
            panic!("entity {n} guards no entity");
        };
        assert!(!world.contains(named), "entity {n} guards {named:?}");
    }
}
