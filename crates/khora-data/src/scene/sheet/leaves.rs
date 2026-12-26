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

//! The leaves of a component: the values a sheet compares and merges as one.
//!
//! Everything is a leaf but a struct and an enum's variant that hold named
//! values, which are looked into; a newtype is looked through.

use super::leaf_path::{LeafPath, LeafStep};
use crate::scene::component_registration::FieldMerge;
use crate::scene::record::{same, Record, VariantPayload};

/// The record name of [`Gauge`](khora_core::merge::Gauge).
pub(super) const GAUGE: &str = "khora.Gauge";
/// The record name of [`Counter`](khora_core::merge::Counter).
pub(super) const COUNTER: &str = "khora.Counter";
/// The record name of [`Best`](khora_core::merge::Best).
pub(super) const BEST: &str = "khora.Best";

/// The engine's own structs that are one value, by record name and fields.
///
/// Their numbers mean something together only: a rotation mixed from two is none.
/// The fields are named so a game's own struct of the same name is looked into.
const WHOLE_STRUCTS: &[(&str, &[&str])] = &[
    ("Vec2", &["x", "y"]),
    ("Vec3", &["x", "y", "z"]),
    ("Vec4", &["x", "y", "z", "w"]),
    ("Quaternion", &["x", "y", "z", "w"]),
    ("LinearRgba", &["r", "g", "b", "a"]),
    ("Mat4", &["cols"]),
    ("Ray", &["origin", "direction"]),
    (GAUGE, &["current", "max"]),
];

/// The part of a value a path's next step applies to.
enum Place<'r> {
    Value(&'r mut Record),
    Fields(&'r mut Vec<(String, Record)>),
}

/// Calls `visit` on each leaf where `now` differs from `below`, with its path
/// and the two values, newtypes taken off.
///
/// `rules` are the component's: a field they keep whole is a leaf.
pub(super) fn walk<'r>(
    rules: &[FieldMerge],
    below: &'r Record,
    now: &'r Record,
    visit: &mut impl FnMut(&LeafPath, &'r Record, &'r Record),
) {
    into_value(rules, &mut LeafPath::default(), below, now, visit);
}

/// Returns the value at `path` in `component`, newtypes taken off.
///
/// `None` when the component has no such field, or is of another variant.
pub(super) fn leaf_mut<'r>(component: &'r mut Record, path: &LeafPath) -> Option<&'r mut Record> {
    let mut place = Place::Value(component);
    for step in &path.0 {
        place = match (step, place) {
            (LeafStep::Field(name), Place::Fields(fields)) => field_mut(fields, name)?,
            (LeafStep::Field(name), Place::Value(value)) => match bare_mut(value) {
                Record::Struct { fields, .. } => field_mut(fields, name)?,
                _ => return None,
            },
            (LeafStep::Variant(name), Place::Value(value)) => match bare_mut(value) {
                Record::Variant {
                    variant, payload, ..
                } if variant == name => match payload {
                    VariantPayload::Struct(fields) => Place::Fields(fields),
                    VariantPayload::Newtype(inner) => Place::Value(inner),
                    _ => return None,
                },
                _ => return None,
            },
            (LeafStep::Variant(_), Place::Fields(_)) => return None,
        };
    }
    match place {
        Place::Value(value) => Some(bare_mut(value)),
        Place::Fields(_) => None,
    }
}

/// Returns the rule the component declares at `path`, one of its own fields.
pub(super) fn rule_at<'m>(rules: &'m [FieldMerge], path: &LeafPath) -> Option<&'m FieldMerge> {
    match path.0.as_slice() {
        [LeafStep::Field(field)] => rules.iter().find(|rule| rule.field == field),
        _ => None,
    }
}

/// Returns `record` without the newtypes around it, but one that carries its own rule.
pub(super) fn bare(record: &Record) -> &Record {
    match record {
        Record::Newtype { name, value } if !carries_a_rule(name) => bare(value),
        _ => record,
    }
}

fn bare_mut(record: &mut Record) -> &mut Record {
    if matches!(record, Record::Newtype { name, .. } if carries_a_rule(name)) {
        return record;
    }
    match record {
        Record::Newtype { value, .. } => bare_mut(value),
        other => other,
    }
}

fn carries_a_rule(name: &str) -> bool {
    name == COUNTER || name == BEST
}

fn field_mut<'r>(fields: &'r mut [(String, Record)], name: &str) -> Option<Place<'r>> {
    fields
        .iter_mut()
        .find(|(field, _)| field == name)
        .map(|(_, value)| Place::Value(value))
}

fn into_value<'r>(
    rules: &[FieldMerge],
    path: &mut LeafPath,
    below: &'r Record,
    now: &'r Record,
    visit: &mut impl FnMut(&LeafPath, &'r Record, &'r Record),
) {
    let (below, now) = (bare(below), bare(now));
    if same(below, now) {
        return;
    }
    if rule_at(rules, path).is_some_and(|rule| rule.whole) {
        return visit(path, below, now);
    }
    match (below, now) {
        (
            Record::Struct { name, fields },
            Record::Struct {
                name: now_name,
                fields: now_fields,
            },
        ) if name == now_name && same_fields(fields, now_fields) && !is_whole(name, fields) => {
            into_fields(rules, path, fields, now_fields, visit);
        }
        (
            Record::Variant {
                enum_name,
                variant,
                payload,
            },
            Record::Variant {
                enum_name: now_enum,
                variant: now_variant,
                payload: now_payload,
            },
        ) if enum_name == now_enum && variant == now_variant => match (payload, now_payload) {
            (VariantPayload::Struct(fields), VariantPayload::Struct(now_fields))
                if same_fields(fields, now_fields) =>
            {
                path.0.push(LeafStep::Variant(variant.clone()));
                into_fields(rules, path, fields, now_fields, visit);
                path.0.pop();
            }
            (VariantPayload::Newtype(inner), VariantPayload::Newtype(now_inner))
                if holds_named_values(inner) && holds_named_values(now_inner) =>
            {
                path.0.push(LeafStep::Variant(variant.clone()));
                into_value(rules, path, inner, now_inner, visit);
                path.0.pop();
            }
            _ => visit(path, below, now),
        },
        _ => visit(path, below, now),
    }
}

fn into_fields<'r>(
    rules: &[FieldMerge],
    path: &mut LeafPath,
    below: &'r [(String, Record)],
    now: &'r [(String, Record)],
    visit: &mut impl FnMut(&LeafPath, &'r Record, &'r Record),
) {
    for ((field, below), (_, now)) in below.iter().zip(now) {
        if same(below, now) {
            continue;
        }
        path.0.push(LeafStep::Field(field.clone()));
        into_value(rules, path, below, now, visit);
        path.0.pop();
    }
}

fn same_fields(a: &[(String, Record)], b: &[(String, Record)]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|((a, _), (b, _))| a == b)
}

fn is_whole(name: &str, fields: &[(String, Record)]) -> bool {
    WHOLE_STRUCTS.iter().any(|(whole, names)| {
        *whole == name
            && names.len() == fields.len()
            && names
                .iter()
                .zip(fields)
                .all(|(name, (field, _))| name == field)
    })
}

/// Returns whether what a variant wraps is worth a path of its own: a struct
/// looked into, a value that carries its rule, or a variant that wraps one.
fn holds_named_values(record: &Record) -> bool {
    match bare(record) {
        Record::Struct { name, fields } => name == GAUGE || !is_whole(name, fields),
        Record::Newtype { .. } => true,
        Record::Variant { payload, .. } => match payload {
            VariantPayload::Struct(_) => true,
            VariantPayload::Newtype(inner) => holds_named_values(inner),
            _ => false,
        },
        _ => false,
    }
}
