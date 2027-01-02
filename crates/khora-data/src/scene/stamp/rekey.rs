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

//! Moving an imprint's entities to where it is rooted: a stamp's ids
//! re-keyed under an imprint root, and an imprint moved to a new root.

use std::collections::HashMap;

use khora_core::asset::AssetUUID;
use khora_core::ecs::PersistentId;

use super::super::apply::LoadFailure;
use super::super::reconcile::Slots;
use super::super::record::{EntityRef, Record, RecordName, VariantPayload};
use super::super::scene_record::{ImprintRecord, PageRecord, SceneRecord};
use super::super::sheet::{ChildOrder, Digest, Placed, RemovedComponents, Sheet, TraitColumn};
use super::{read_stamp, Stack, StampSource};
use crate::scene::record::SharedRecord;

/// Returns the id a stamp entity takes in an imprint rooted at `root`.
///
/// The stamp's root becomes `root`; every other entity is `within(root, id)`,
/// whose namespace is fixed forever: changing it re-keys every saved imprint.
pub(super) fn rekeyed(
    id: PersistentId,
    stamp_root: PersistentId,
    root: PersistentId,
) -> PersistentId {
    if id == stamp_root {
        root
    } else {
        PersistentId::within(root, id)
    }
}

/// Returns every entity of an imprint of `stamp` rooted at `root`, with its id there.
///
/// Each entity is keyed by its path in the stamp: its own id, preceded by the
/// roots of the nested imprints it sits in.
pub(super) fn members(
    stamp: AssetUUID,
    root: PersistentId,
    stamps: &dyn StampSource,
    stack: &mut Stack,
) -> Result<Vec<(Vec<PersistentId>, PersistentId)>, LoadFailure> {
    let record = read_stamp(stamp, stamps, stack)?;
    let stamp_root = record.entities[0];
    let mut all: Vec<(Vec<PersistentId>, PersistentId)> = record
        .entities
        .iter()
        .map(|id| (vec![*id], rekeyed(*id, stamp_root, root)))
        .collect();
    stack.push(stamp);
    for nested in &record.imprints {
        let nested_root = rekeyed(nested.root, stamp_root, root);
        for (path, id) in members(nested.stamp, nested_root, stamps, stack)? {
            if path.len() == 1 && id == nested_root {
                continue;
            }
            let mut full = vec![nested.root];
            full.extend(path);
            all.push((full, id));
        }
    }
    stack.pop();
    Ok(all)
}

/// Adds to `slots` where each member of an imprint of `stamp` rooted at `root` is.
///
/// A nested imprint's root is a member of the outer one.
pub(super) fn slots(
    stamp: AssetUUID,
    root: PersistentId,
    stamps: &dyn StampSource,
    stack: &mut Stack,
    slots: &mut Slots,
) -> Result<(), LoadFailure> {
    let record = read_stamp(stamp, stamps, stack)?;
    let stamp_root = record.entities[0];
    let own = record.entities.iter().filter(|id| **id != stamp_root);
    slots
        .of
        .extend(own.map(|id| (rekeyed(*id, stamp_root, root), (root, *id))));
    stack.push(stamp);
    for nested in &record.imprints {
        let nested_root = rekeyed(nested.root, stamp_root, root);
        self::slots(nested.stamp, nested_root, stamps, stack, slots)?;
    }
    stack.pop();
    Ok(())
}

/// Adds to `map` the re-keying that moves an imprint of `stamp` from `from` to `to`.
///
/// A member that `known` knows goes under that id instead, and the members of the imprint
/// it roots, if it does, within it.
pub(super) fn moved(
    stamp: AssetUUID,
    (from, to): (PersistentId, PersistentId),
    known: &dyn Fn(PersistentId) -> Option<PersistentId>,
    stamps: &dyn StampSource,
    stack: &mut Stack,
    map: &mut HashMap<PersistentId, PersistentId>,
) -> Result<(), LoadFailure> {
    let record = read_stamp(stamp, stamps, stack)?;
    let stamp_root = record.entities[0];
    let place = |id: PersistentId| {
        let was = rekeyed(id, stamp_root, from);
        let own = (id != stamp_root).then(|| known(was)).flatten();
        (was, own.unwrap_or_else(|| rekeyed(id, stamp_root, to)))
    };
    map.extend(record.entities.iter().map(|id| place(*id)));
    stack.push(stamp);
    for nested in &record.imprints {
        moved(nested.stamp, place(nested.root), known, stamps, stack, map)?;
    }
    stack.pop();
    Ok(())
}

/// Returns `value` with every entity it refers to re-keyed through `map`.
pub(super) fn remap_value(value: &Record, map: &HashMap<PersistentId, PersistentId>) -> Record {
    referring(value, &|id| {
        EntityRef::Id(map.get(&id).copied().unwrap_or(id))
    })
}

fn refers(value: &Record) -> bool {
    match value {
        Record::Entity(_) => true,
        Record::Some(v) | Record::Newtype { value: v, .. } => refers(v),
        Record::Seq(v) | Record::TupleStruct { fields: v, .. } => v.iter().any(refers),
        Record::Map(v) => v.iter().any(|(k, v)| refers(k) || refers(v)),
        Record::Struct { fields, .. } => fields.iter().any(|(_, v)| refers(v)),
        Record::Variant { payload, .. } => match payload {
            VariantPayload::Unit => false,
            VariantPayload::Newtype(v) => refers(v),
            VariantPayload::Tuple(v) => v.iter().any(refers),
            VariantPayload::Struct(v) => v.iter().any(|(_, v)| refers(v)),
        },
        _ => false,
    }
}
fn remap_cell(value: &SharedRecord, map: &HashMap<PersistentId, PersistentId>) -> SharedRecord {
    if refers(value) {
        remap_value(value, map).into()
    } else {
        value.clone()
    }
}

/// Returns `value` with every entity it refers to written as `to` says.
pub(in crate::scene) fn referring(
    value: &Record,
    to: &impl Fn(PersistentId) -> EntityRef,
) -> Record {
    let all = |items: &[Record]| items.iter().map(|item| referring(item, to)).collect();
    let named = |fields: &[(RecordName, Record)]| {
        fields
            .iter()
            .map(|(name, value)| (name.clone(), referring(value, to)))
            .collect()
    };
    match value {
        Record::Entity(EntityRef::Id(id)) => Record::Entity(to(*id)),
        Record::Some(inner) => Record::Some(Box::new(referring(inner, to))),
        Record::Seq(items) => Record::Seq(all(items)),
        Record::Map(entries) => Record::Map(
            entries
                .iter()
                .map(|(key, value)| (referring(key, to), referring(value, to)))
                .collect(),
        ),
        Record::Struct { name, fields } => Record::Struct {
            name: name.clone(),
            fields: named(fields),
        },
        Record::TupleStruct { name, fields } => Record::TupleStruct {
            name: name.clone(),
            fields: all(fields),
        },
        Record::Newtype { name, value } => Record::Newtype {
            name: name.clone(),
            value: Box::new(referring(value, to)),
        },
        Record::Variant {
            enum_name,
            variant,
            payload,
        } => Record::Variant {
            enum_name: enum_name.clone(),
            variant: variant.clone(),
            payload: match payload {
                VariantPayload::Unit => VariantPayload::Unit,
                VariantPayload::Newtype(inner) => {
                    VariantPayload::Newtype(Box::new(referring(inner, to)))
                }
                VariantPayload::Tuple(items) => VariantPayload::Tuple(all(items)),
                VariantPayload::Struct(fields) => VariantPayload::Struct(named(fields)),
            },
        },
        other => other.clone(),
    }
}

pub(super) fn remap_ids(
    ids: &[PersistentId],
    map: &HashMap<PersistentId, PersistentId>,
) -> Vec<PersistentId> {
    ids.iter()
        .map(|id| map.get(id).copied().unwrap_or(*id))
        .collect()
}

/// Returns `record` with every entity it names re-keyed through `map`.
///
/// That covers its ids, its references, its imprints' roots and their differences.
pub(in crate::scene) fn remap_record(
    record: &SceneRecord,
    map: &HashMap<PersistentId, PersistentId>,
) -> SceneRecord {
    SceneRecord {
        declared: record.declared.clone(),
        entities: remap_ids(&record.entities, map),
        pages: record
            .pages
            .iter()
            .map(|page| PageRecord {
                components: page.components.clone(),
                rows: remap_ids(&page.rows, map),
                columns: page
                    .columns
                    .iter()
                    .map(|column| column.iter().map(|value| remap_cell(value, map)).collect())
                    .collect(),
            })
            .collect(),
        imprints: record
            .imprints
            .iter()
            .map(|imprint| ImprintRecord {
                root: map.get(&imprint.root).copied().unwrap_or(imprint.root),
                stamp: imprint.stamp,
                sheet: remap_sheet(&imprint.sheet, map),
            })
            .collect(),
    }
}

/// Returns `sheet` with every entity it names re-keyed through `map`.
pub(in crate::scene) fn remap_sheet(
    sheet: &Sheet,
    map: &HashMap<PersistentId, PersistentId>,
) -> Sheet {
    let to = |id: &PersistentId| map.get(id).copied().unwrap_or(*id);
    let order = |order: &ChildOrder| ChildOrder {
        parent: order.parent.as_ref().map(to),
        placed: order
            .placed
            .iter()
            .map(|place| Placed {
                child: to(&place.child),
                after: place.after.as_ref().map(to),
                before: place.before.as_ref().map(to),
            })
            .collect(),
    };
    Sheet {
        traits: sheet
            .traits
            .iter()
            .map(|column| remap_column(column, map))
            .collect(),
        drawn: remap_record(&sheet.drawn, map),
        added: remap_record(&sheet.added, map),
        removed: sheet
            .removed
            .iter()
            .map(|entry| RemovedComponents {
                entity: to(&entry.entity),
                components: entry.components.clone(),
            })
            .collect(),
        erased: remap_ids(&sheet.erased, map),
        orders: sheet.orders.iter().map(order).collect(),
        witnesses: remap_record(&sheet.witnesses, map),
        declared: sheet.declared.clone(),
        redeclared: sheet.redeclared.clone(),
    }
}

/// Returns `column` re-keyed through `map`, a digest taken again from the value it stands
/// for where the column has it: a value that refers to an entity changes with it.
fn remap_column(column: &TraitColumn, map: &HashMap<PersistentId, PersistentId>) -> TraitColumn {
    let values = |values: &[Record]| -> Vec<Record> {
        values.iter().map(|value| remap_value(value, map)).collect()
    };
    let was = values(&column.was);
    TraitColumn {
        component: column.component.clone(),
        path: column.path.clone(),
        rows: remap_ids(&column.rows, map),
        below: match was.is_empty() {
            true => column.below.clone(),
            false => was.iter().map(Digest::of).collect(),
        },
        values: values(&column.values),
        was,
    }
}

/// Returns `record` re-keyed through `map`, its imprints' members moved with their roots.
///
/// `map` is extended with the members of every imprint whose root it moves,
/// so the imprints' differences name the members at their new place.
pub(super) fn moved_record(
    record: &SceneRecord,
    map: &mut HashMap<PersistentId, PersistentId>,
    stamps: &dyn StampSource,
    stack: &mut Stack,
) -> Result<SceneRecord, LoadFailure> {
    for imprint in &record.imprints {
        let to = map.get(&imprint.root).copied().unwrap_or(imprint.root);
        if to != imprint.root {
            let place = (imprint.root, to);
            moved(imprint.stamp, place, &|_| None, stamps, stack, map)?;
        }
    }
    Ok(remap_record(record, map))
}
