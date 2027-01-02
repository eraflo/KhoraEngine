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

//! The values one side changed that have no form in the types the merge reads them under.

use std::collections::HashMap;

use khora_core::ecs::PersistentId;

use super::value::same_held;
use crate::scene::component_registration::registration_named;
use crate::scene::declared_cells::value_written;
use crate::scene::load::pages::{components_of, Components};
use crate::scene::record::{Record, ReportEntry, ReportKind, VariantPayload};
use crate::scene::scene_record::SceneRecord;

/// A value of one side the merged scene cannot hold.
pub(super) struct Unfit {
    /// The scene's entity it is listed at: its own, or its imprint's root.
    pub(super) under: PersistentId,
    pub(super) entity: PersistentId,
    pub(super) component: String,
    pub(super) path: String,
}

/// Returns the values of `side` that reading it dropped, as `said` tells, and it had
/// changed from `base`.
///
/// One it left as it was is the other side's to change.
pub(super) fn unfit(base: &SceneRecord, side: &SceneRecord, said: &[ReportEntry]) -> Vec<Unfit> {
    let mut dropped = said.iter();
    if !dropped.any(|entry| entry.kind == ReportKind::Dropped) {
        return Vec::new();
    }
    let (was, now) = (Held::of(base), Held::of(side));
    let dropped = said.iter();
    let dropped = dropped.filter(|entry| entry.kind == ReportKind::Dropped);
    let unfit = dropped.filter_map(|entry| {
        let (entity, component) = (entry.entity?, entry.component.as_deref()?);
        let value = |held: &Held<'_>| held.value(entity, component, &entry.path);
        if same_held(value(&was).as_ref(), value(&now).as_ref()) {
            return None;
        }
        Some(Unfit {
            under: *now.under.get(&entity).unwrap_or(&entity),
            entity,
            component: component.to_owned(),
            path: entry.path.clone(),
        })
    });
    unfit.collect()
}

/// The components a record holds as its file has them, its sheets' included.
struct Held<'r> {
    components: HashMap<PersistentId, Vec<Components<'r>>>,
    /// The imprint each member a sheet gives something to is of.
    under: HashMap<PersistentId, PersistentId>,
}

impl<'r> Held<'r> {
    fn of(record: &'r SceneRecord) -> Self {
        let mut components: HashMap<PersistentId, Vec<Components<'_>>> = HashMap::new();
        let mut under = HashMap::new();
        for (id, held) in components_of(record) {
            components.entry(id).or_default().push(held);
        }
        for imprint in &record.imprints {
            for part in [&imprint.sheet.added, &imprint.sheet.drawn] {
                for (id, held) in components_of(part) {
                    components.entry(id).or_default().push(held);
                    under.insert(id, imprint.root);
                }
            }
        }
        Self { components, under }
    }

    /// Returns the value at `path` in the component `name` of `entity`, or the whole
    /// component when `path`, as a report writes it, leads nowhere there.
    fn value(&self, entity: PersistentId, name: &str, path: &str) -> Option<Record> {
        let is_it = |held: &str| {
            held == name || registration_named(held).is_some_and(|known| known.type_name == name)
        };
        let mut held = self.components.get(&entity)?.iter().flatten();
        let (_, held) = held.find(|(held, _)| is_it(held))?;
        Some(value_written(value_at(held, path).unwrap_or(held)))
    }
}

/// Returns the value at `path`, as a report writes one, in `record`.
///
/// `None` when no such place is there, or it is inside a map entry whose key is no name.
fn value_at<'r>(record: &'r Record, path: &str) -> Option<&'r Record> {
    let path = path.strip_prefix('.').unwrap_or(path);
    match record {
        Record::Newtype { value, .. } | Record::Some(value) => return value_at(value, path),
        _ if path.is_empty() => return Some(record),
        _ => {}
    }
    match record {
        Record::Struct { fields, .. } => {
            let fields = fields.iter().map(|(name, value)| (name.as_str(), value));
            value_under(fields, path)
        }
        Record::Map(entries) => {
            let named = entries.iter().filter_map(|(name, value)| match name {
                Record::Str(name) => Some((name.as_str(), value)),
                _ => None,
            });
            value_under(named, path)
        }
        Record::Seq(items) | Record::TupleStruct { fields: items, .. } => item_at(items, path),
        Record::Variant {
            variant, payload, ..
        } => {
            let inside = after_name(path, variant)?;
            match payload {
                VariantPayload::Newtype(held) => value_at(held, inside),
                VariantPayload::Struct(fields) => {
                    let fields = fields.iter().map(|(name, value)| (name.as_str(), value));
                    value_under(fields, inside.strip_prefix('.')?)
                }
                VariantPayload::Tuple(items) => item_at(items, inside),
                VariantPayload::Unit => None,
            }
        }
        _ => None,
    }
}

fn value_under<'r>(
    mut named: impl Iterator<Item = (&'r str, &'r Record)>,
    path: &str,
) -> Option<&'r Record> {
    named.find_map(|(name, value)| value_at(value, after_name(path, name)?))
}

fn item_at<'r>(items: &'r [Record], path: &str) -> Option<&'r Record> {
    let (index, inside) = path.strip_prefix('[')?.split_once(']')?;
    value_at(items.get(index.parse::<usize>().ok()?)?, inside)
}

/// Returns what follows the step `name` at the start of `path`.
fn after_name<'p>(path: &'p str, name: &str) -> Option<&'p str> {
    let inside = path.strip_prefix(name)?;
    (inside.is_empty() || inside.starts_with(['.', '['])).then_some(inside)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A place is found as a report names it, whichever form the file gives a value.
    #[test]
    fn a_value_is_found_where_a_report_says() {
        let named = |fields: Vec<(&str, Record)>| {
            let entries = fields.into_iter();
            Record::Map(
                entries
                    .map(|(name, value)| (Record::Str(name.to_owned()), value))
                    .collect(),
            )
        };
        let beast = Record::Variant {
            enum_name: "Form".to_owned(),
            variant: "Beast".to_owned(),
            payload: VariantPayload::Struct(vec![("claws".to_owned(), Record::I64(4))]),
        };
        let written = named(vec![("Beast", named(vec![("claws", Record::I64(5))]))]);
        let herd = named(vec![("beasts", Record::Seq(vec![beast, written]))]);
        let at = |path| value_at(&herd, path);
        assert_eq!(at("beasts[0].Beast.claws"), Some(&Record::I64(4)));
        assert_eq!(at("beasts[1].Beast.claws"), Some(&Record::I64(5)));
        assert_eq!(at("beasts[2]"), None);
        assert_eq!(at("beast"), None);
        assert_eq!(at(""), Some(&herd));
    }
}
