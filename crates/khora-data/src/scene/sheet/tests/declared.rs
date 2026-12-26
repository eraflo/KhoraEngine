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

//! Components a script declares, which no registration describes.

use khora_core::script::ScriptValue;

use super::*;
use crate::ecs::{
    ComponentProvenance, FieldKind, PackedField, PackedLayout, RuntimeComponentDecl, SemanticDomain,
};

/// The name of the component the tests declare.
const ARMOUR: &str = "SheetArmour";

/// Declares the component in `world`, its fields all `int`s that start at 0.
fn declare(world: &mut World, fields: &[&str]) {
    let field = |name: &&str| PackedField {
        name: (*name).to_owned(),
        kind: FieldKind::Int,
        default: ScriptValue::Int(0),
    };
    let layout = PackedLayout::new(fields.iter().map(field).collect()).expect("a valid layout");
    world
        .register_runtime_component(RuntimeComponentDecl {
            name: ARMOUR.to_owned(),
            domain: SemanticDomain::Physics,
            provenance: ComponentProvenance::Authored,
            resumable: false,
            layout,
        })
        .expect("the name is free");
}

/// Entity `n` of `world` given the component, holding `values`.
fn give(world: &mut World, n: u64, values: &[(&str, i64)]) {
    let key = world.components().key_named(ARMOUR).expect("declared");
    let values = values
        .iter()
        .map(|(field, value)| ((*field).to_owned(), ScriptValue::Int(*value)))
        .collect();
    let entity = at(world, n);
    world
        .add_runtime_component(entity, key, &ScriptValue::Struct(values))
        .expect("the values fit");
}

/// The entities 1 to 3, each of `held` with its values, under a declaration of `fields`.
fn armoured(fields: &[&str], held: &[(u64, &[(&str, i64)])]) -> SceneRecord {
    level(|world| {
        declare(world, fields);
        for n in 1..=3 {
            place(world, n, crate::ecs::Transform::identity());
        }
        for (n, values) in held {
            give(world, *n, values);
        }
    })
}

/// With no registration, the rule is to keep: field by field all the same.
#[test]
fn a_declared_component_is_merged_field_by_field() {
    let fields = ["plate", "wear"];
    let of = |plate, wear| armoured(&fields, &[(1, &[("plate", plate), ("wear", wear)])]);
    let (merged, report) = laid(&of(1, 1), &of(1, 5), &of(9, 1));
    assert_same_world(&merged, &of(9, 5));
    assert_eq!(report, []);

    let (merged, report) = laid(&of(1, 1), &of(5, 5), &of(9, 1));
    assert_same_world(&merged, &of(5, 5));
    assert_eq!(report, [entry(1, ARMOUR, "plate", ReportKind::BothChanged)]);
}

/// The script gave the component a field since the sheet was taken: the level's
/// declaration is the one its values are read by, and what the sheet gives is read under it too.
#[test]
fn a_declaration_the_level_relaid_out_stands() {
    let old = ["plate"];
    let below = armoured(&old, &[(1, &[("plate", 1)])]);
    let now = armoured(&old, &[(1, &[("plate", 1)]), (2, &[("plate", 2)])]);
    let today = armoured(&["plate", "wear"], &[(1, &[("plate", 1), ("wear", 7)])]);

    let (merged, report) = laid(&below, &now, &today);
    assert_eq!(report, []);
    let read = edited(&merged, |_| {});
    let of = |record, n| components(record, id(n))[ARMOUR].clone();
    assert_eq!(of(&read, 1), of(&today, 1), "the level's own value is lost");
    assert_eq!(merged.declared, today.declared);
}
