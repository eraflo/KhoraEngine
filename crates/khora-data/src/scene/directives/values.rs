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

//! Where a value is in a component, by the path a report writes, and what stands there.

use crate::scene::record::{Record, RecordName, VariantPayload};

/// What stands at a path.
pub(super) enum Held<'r> {
    Value(&'r mut Record),
    /// The fields a variant holds by name: they are no value of their own.
    Fields(&'r mut Vec<(RecordName, Record)>),
}

/// Returns the steps of `path`, as a report writes it.
pub(super) fn steps(path: &str) -> Vec<&str> {
    path.split('.').filter(|step| !step.is_empty()).collect()
}

/// Returns whether `path` is `group`, or beneath it.
pub(super) fn is_in(path: &str, group: &str) -> bool {
    let rest = path.strip_prefix(group);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// Returns what is at `path` in `value`; `None` where it has no such field, or is of another
/// variant.
pub(super) fn held_at<'r>(value: &'r mut Record, path: &[&str]) -> Option<Held<'r>> {
    let Some((first, rest)) = path.split_first() else {
        return Some(Held::Value(value));
    };
    match value {
        Record::Some(inner) | Record::Newtype { value: inner, .. } => held_at(inner, path),
        Record::Struct { fields, .. } => held_at(field(fields, first)?, rest),
        Record::Map(entries) => {
            let is_it = |key: &Record| matches!(key, Record::Str(key) if key == first);
            let (_, inner) = entries.iter_mut().find(|(key, _)| is_it(key))?;
            held_at(inner, rest)
        }
        Record::Variant {
            variant, payload, ..
        } if variant == first => match (payload, rest.split_first()) {
            (VariantPayload::Newtype(inner), _) => held_at(inner, rest),
            (VariantPayload::Struct(fields), None) => Some(Held::Fields(fields)),
            (VariantPayload::Struct(fields), Some((first, rest))) => {
                held_at(field(fields, first)?, rest)
            }
            _ => None,
        },
        _ => None,
    }
}

/// Returns the value at `path` in `value`; `None` where [`held_at`] finds none.
pub(super) fn value_at<'r>(value: &'r mut Record, path: &[&str]) -> Option<&'r mut Record> {
    match held_at(value, path)? {
        Held::Value(value) => Some(value),
        Held::Fields(_) => None,
    }
}

/// Adds the field `path` ends with, holding `given`, where the rest of it leads in `value`.
///
/// Returns `false`, and changes nothing, where it leads nowhere a field can be.
pub(super) fn add_field(value: &mut Record, path: &[&str], given: Record) -> bool {
    let Some((name, holder)) = path.split_last() else {
        return false;
    };
    let mut holder = match held_at(value, holder) {
        Some(Held::Fields(fields)) => {
            fields.push(((*name).into(), given));
            return true;
        }
        Some(Held::Value(holder)) => holder,
        None => return false,
    };
    while let Record::Some(inner) | Record::Newtype { value: inner, .. } = holder {
        holder = inner;
    }
    match holder {
        Record::Struct { fields, .. } => fields.push(((*name).into(), given)),
        Record::Map(entries) => entries.push((Record::Str((*name).to_owned()), given)),
        _ => return false,
    }
    true
}

fn field<'r>(fields: &'r mut [(RecordName, Record)], name: &str) -> Option<&'r mut Record> {
    let mut fields = fields.iter_mut();
    fields
        .find(|(field, _)| field == name)
        .map(|(_, value)| value)
}
