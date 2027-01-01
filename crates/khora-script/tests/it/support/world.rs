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

//! The world a script runs in: an instance's fields, and the components of a
//! frame.

use std::sync::Arc;

use khora_core::ecs::entity::EntityId;
use khora_core::script::{
    ColumnSnapshot, ComponentName, ComponentProjection, FrameComponents, ProjectedComponent,
    ScriptValue,
};
use khora_script::arena::{Persisted, PersistentStore};
use khora_script::{Host, Program, Value};

/// The entity a script runs for.
pub const SUBJECT: EntityId = entity(1);

/// Returns the first entity to hold `index`.
pub const fn entity(index: u32) -> EntityId {
    EntityId {
        index,
        generation: 1,
    }
}

/// Returns a fresh store of `behavior`'s fields, built as the engine builds
/// one, from the layout alone: every field at its default, the first state
/// entered with its data, every countdown armed. No code runs for it.
pub fn fresh_store(program: &Program, behavior: &str) -> PersistentStore {
    program
        .layout(behavior)
        .unwrap_or_else(|| panic!("`{behavior}` is a behavior of the program"))
        .fresh_store()
}

/// Returns a host running a fresh instance of `behavior` for [`SUBJECT`].
pub fn instance(program: &Program, behavior: &str) -> Host {
    Host::new()
        .with_fields(fresh_store(program, behavior))
        .for_entity(SUBJECT)
}

/// Returns what the field `name` of the instance of `behavior` in `host`
/// holds, `None` when the behavior has no such field.
pub fn field<'h>(
    program: &Program,
    behavior: &str,
    name: &str,
    host: &'h Host,
) -> Option<&'h Persisted> {
    host.fields.get(program.layout(behavior)?.slot_of(name)?)
}

/// Returns the number the field `name` of the instance of `behavior` in
/// `host` holds, `None` when it holds anything else.
pub fn int_field(program: &Program, behavior: &str, name: &str, host: &Host) -> Option<i64> {
    match field(program, behavior, name, host) {
        Some(Persisted::Scalar(Value::Int(value))) => Some(*value),
        _ => None,
    }
}

/// Returns the [`int_field`] of each of `names`.
pub fn int_fields<const N: usize>(
    program: &Program,
    behavior: &str,
    names: [&str; N],
    host: &Host,
) -> [Option<i64>; N] {
    names.map(|name| int_field(program, behavior, name, host))
}

/// Returns the struct holding `fields`, as a component is given to a script.
pub fn record(fields: &[(&str, ScriptValue)]) -> ScriptValue {
    ScriptValue::Struct(
        fields
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.clone()))
            .collect(),
    )
}

/// A column of rows already converted.
pub struct Rows(pub Vec<ScriptValue>);

impl ColumnSnapshot for Rows {
    fn len(&self) -> usize {
        self.0.len()
    }

    fn read(&self, row: usize) -> ScriptValue {
        self.0[row].clone()
    }
}

/// Returns the component `name` as the frame's view gives it: the row of each
/// of `holders`, in order, and the value a fresh one has.
pub fn projected(
    name: &str,
    holders: &[(EntityId, ScriptValue)],
    default: ScriptValue,
) -> ProjectedComponent {
    let rows = holders.iter().map(|(_, row)| row.clone()).collect();
    let index = holders
        .iter()
        .enumerate()
        .map(|(row, (entity, _))| (*entity, (0, row as u32)))
        .collect();
    ProjectedComponent::new(
        ComponentName::new(name),
        vec![Box::new(Rows(rows))],
        index,
        Some(default),
    )
}

/// Returns `host` with `components` as what its scripts read this frame.
pub fn seeing(mut host: Host, components: Vec<ProjectedComponent>) -> Host {
    host.components = FrameComponents::new(Arc::new(ComponentProjection::new(components)));
    host
}

/// Returns seven holders of `Health`, `entity(10)` to `entity(70)` with a
/// `current` of 1 to 7, in no order; each has a `Regen`, and `entity(40)` is
/// `Dead`.
pub fn crowd() -> Vec<ProjectedComponent> {
    let health = |current: i64| {
        record(&[
            ("current", ScriptValue::Int(current)),
            ("max", ScriptValue::Int(10)),
        ])
    };
    let regen = record(&[("rate", ScriptValue::Float(1.0))]);
    let dead = record(&[("since", ScriptValue::Float(0.0))]);
    let healths = [7, 3, 1, 6, 4, 2, 5].map(|n| (entity(n * 10), health(i64::from(n))));
    let regens = [5, 1, 7, 2, 6, 3, 4].map(|n| (entity(n * 10), regen.clone()));
    vec![
        projected("Health", &healths, health(100)),
        projected("Regen", &regens, regen),
        projected("Dead", &[(entity(40), dead.clone())], dead),
    ]
}

/// Returns a host for [`SUBJECT`] in a world with a `Health` and a
/// `Collider` that nobody holds: what a script spawning them reads.
pub fn spawning_host() -> Host {
    let health = record(&[
        ("current", ScriptValue::Int(100)),
        ("max", ScriptValue::Int(100)),
    ]);
    let collider = record(&[
        ("friction", ScriptValue::Float(0.5)),
        ("is_sensor", ScriptValue::Bool(false)),
    ]);
    seeing(
        Host::new().for_entity(SUBJECT),
        vec![
            projected("Health", &[], health),
            projected("Collider", &[], collider),
        ],
    )
}

/// Returns the entity `value` is.
pub fn entity_of(value: &Value) -> EntityId {
    match value {
        Value::Entity(entity) => *entity,
        other => panic!("an entity, not {other:?}"),
    }
}
