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

//! A behavior's state companion (`Guard#state`): the fixed fields the engine
//! keeps of a running instance beside the behavior's own, read as a
//! [`ScriptSnapshot`] and written from one.

use khora_core::script::value_serde::{from_value, to_value, ValueSerdeError};
use khora_core::script::{InstanceLifecycle, ScriptSnapshot, ScriptValue};

/// Returns the companion's fields, in its layout's order, recording `snapshot`.
///
/// The snapshot's `fields` are the behavior's component's, and are left out.
///
/// # Errors
///
/// When a countdown, a suspended sequence or a fault does not convert to a
/// script value.
pub fn companion_row(
    snapshot: &ScriptSnapshot,
) -> Result<Vec<(String, ScriptValue)>, ValueSerdeError> {
    let text = |value: &Option<String>| value.clone().map_or(ScriptValue::Null, ScriptValue::Str);
    Ok(vec![
        ("state".to_owned(), text(&snapshot.state)),
        (
            "state_fields".to_owned(),
            ScriptValue::Struct(snapshot.state_fields.clone()),
        ),
        ("timers".to_owned(), to_value(&snapshot.timers)?),
        ("pending".to_owned(), to_value(&snapshot.pending)?),
        (
            "spawned".to_owned(),
            ScriptValue::Bool(snapshot.lifecycle.spawned),
        ),
        ("fault".to_owned(), to_value(&snapshot.lifecycle.fault)?),
        (
            "resume_failed".to_owned(),
            to_value(&snapshot.lifecycle.resume_failed)?,
        ),
        (
            "owed".to_owned(),
            ScriptValue::Float(snapshot.lifecycle.owed),
        ),
        (
            "update_owed".to_owned(),
            ScriptValue::Float(snapshot.lifecycle.update_owed),
        ),
        (
            "fixed_owed".to_owned(),
            ScriptValue::Array(
                snapshot
                    .lifecycle
                    .fixed_owed
                    .iter()
                    .map(|step| ScriptValue::Float(*step))
                    .collect(),
            ),
        ),
    ])
}

/// Returns the snapshot a companion's fields record, its `fields` empty.
///
/// A field the companion does not declare is ignored.
///
/// # Errors
///
/// When a required field is missing or holds the wrong type.
pub fn companion_snapshot(
    row: &[(String, ScriptValue)],
) -> Result<ScriptSnapshot, ValueSerdeError> {
    let field = |name: &str| {
        row.iter()
            .find(|(known, _)| known == name)
            .map(|(_, value)| value)
            .ok_or_else(|| ValueSerdeError(format!("a state companion with no `{name}`")))
    };
    let flag = |name: &str| match field(name)? {
        ScriptValue::Bool(value) => Ok(*value),
        other => Err(ValueSerdeError(format!(
            "`{name}` is a flag, not {}",
            other.type_name()
        ))),
    };
    let seconds = |name: &str, value: &ScriptValue| match value {
        ScriptValue::Float(seconds) => Ok(*seconds),
        other => Err(ValueSerdeError(format!(
            "`{name}` is in seconds, not {}",
            other.type_name()
        ))),
    };
    let state = match field("state")? {
        ScriptValue::Null => None,
        ScriptValue::Str(name) => Some(name.clone()),
        other => {
            return Err(ValueSerdeError(format!(
                "`state` is a state's name, not {}",
                other.type_name()
            )))
        }
    };
    let state_fields = match field("state_fields")? {
        ScriptValue::Struct(fields) => fields.clone(),
        ScriptValue::Null => Vec::new(),
        other => {
            return Err(ValueSerdeError(format!(
                "`state_fields` is a state's data, not {}",
                other.type_name()
            )))
        }
    };
    let snapshot = ScriptSnapshot {
        state,
        state_fields,
        timers: from_value(field("timers")?)?,
        pending: from_value(field("pending")?)?,
        lifecycle: InstanceLifecycle {
            spawned: flag("spawned")?,
            fault: from_value(field("fault")?)?,
            resume_failed: from_value(field("resume_failed")?)?,
            owed: seconds("owed", field("owed")?)?,
            update_owed: seconds("update_owed", field("update_owed")?)?,
            fixed_owed: match field("fixed_owed")? {
                ScriptValue::Array(steps) => steps
                    .iter()
                    .map(|step| seconds("fixed_owed", step))
                    // A step lasts longer than zero: one that does not is no step.
                    .filter(|step| step.as_ref().map_or(true, |step| *step > 0.0))
                    .collect::<Result<_, _>>()?,
                other => {
                    return Err(ValueSerdeError(format!(
                        "`fixed_owed` is a list of steps, not {}",
                        other.type_name()
                    )))
                }
            },
        },
        ..ScriptSnapshot::default()
    };
    Ok(snapshot)
}

#[cfg(test)]
mod tests;
