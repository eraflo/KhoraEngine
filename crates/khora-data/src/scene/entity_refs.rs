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

//! The entities a record's values refer to, and the parent a row names.

use std::collections::HashSet;

use khora_core::ecs::PersistentId;

use super::record::Record;
use super::scene_record::SceneRecord;
use super::sheet::Sheet;
use crate::scene::record::SharedRecord;

/// Adds to `found` every entity `value` refers to.
fn entities_in(value: &Record, found: &mut HashSet<PersistentId>) {
    use super::record::{EntityRef, VariantPayload};
    match value {
        Record::Entity(EntityRef::Id(id)) => {
            found.insert(*id);
        }
        Record::Some(inner) | Record::Newtype { value: inner, .. } => entities_in(inner, found),
        Record::Seq(items) | Record::TupleStruct { fields: items, .. } => {
            items.iter().for_each(|item| entities_in(item, found))
        }
        Record::Map(entries) => entries.iter().for_each(|(key, value)| {
            entities_in(key, found);
            entities_in(value, found);
        }),
        Record::Struct { fields, .. } => fields
            .iter()
            .for_each(|(_, value)| entities_in(value, found)),
        Record::Variant { payload, .. } => match payload {
            VariantPayload::Unit => {}
            VariantPayload::Newtype(inner) => entities_in(inner, found),
            VariantPayload::Tuple(items) => items.iter().for_each(|item| entities_in(item, found)),
            VariantPayload::Struct(fields) => fields
                .iter()
                .for_each(|(_, value)| entities_in(value, found)),
        },
        _ => {}
    }
}

/// Returns whether `value` refers to an entity.
pub(crate) fn refers(value: &Record) -> bool {
    let mut found = HashSet::new();
    entities_in(value, &mut found);
    !found.is_empty()
}

/// Returns whether `value` refers to an entity not `within`.
pub(crate) fn refers_outside(value: &Record, within: &HashSet<PersistentId>) -> bool {
    let mut found = HashSet::new();
    entities_in(value, &mut found);
    !found.is_subset(within)
}

/// Returns every entity `record`'s values refer to.
pub(crate) fn referenced(record: &SceneRecord) -> Vec<PersistentId> {
    let mut found = HashSet::new();
    for value in record
        .pages
        .iter()
        .flat_map(|page| page.columns.iter().flatten())
    {
        entities_in(value, &mut found);
    }
    found.into_iter().collect()
}

/// Returns every entity the values `sheet` gives refer to.
pub(crate) fn named_in(sheet: &Sheet) -> HashSet<PersistentId> {
    let mut found = HashSet::new();
    for value in sheet.traits.iter().flat_map(|column| &column.values) {
        entities_in(value, &mut found);
    }
    found.extend(referenced(&sheet.drawn));
    found.extend(referenced(&sheet.added));
    found
}

/// Returns the entities `record`'s values refer to that it does not list.
pub(crate) fn named_outside(record: &SceneRecord) -> Vec<PersistentId> {
    let listed: HashSet<PersistentId> = record.entities.iter().copied().collect();
    let mut named = referenced(record);
    named.retain(|id| !listed.contains(id));
    named
}

/// Returns `record`'s entities, then those its values refer to besides.
pub(crate) fn with_named(record: &SceneRecord) -> Vec<PersistentId> {
    let mut entities = record.entities.clone();
    entities.extend(named_outside(record));
    entities
}

/// Returns the entity an entity's `Parent` names, if it has one.
pub(crate) fn parent_in(components: &[(String, SharedRecord)]) -> Option<PersistentId> {
    let (_, parent) = components.iter().find(|(name, _)| name == "Parent")?;
    let mut found = HashSet::new();
    entities_in(parent, &mut found);
    found.into_iter().next()
}
