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

//! What the tests read in a sheet, and how they rewrite one as an older build
//! or a hostile hand would have written it.

use std::collections::BTreeSet;

use khora_data::scene::record::RecordName;
use khora_data::scene::record::VariantPayload;
use khora_data::scene::{Digest, LeafPath, LeafStep, Sheet, TraitColumn};

use super::*;

/// The path `steps` spells, a step naming a variant written `<Name>`.
pub(super) fn path(steps: &[&str]) -> LeafPath {
    let step = |step: &&str| match step.strip_prefix('<') {
        Some(variant) => LeafStep::Variant(variant.trim_end_matches('>').to_owned()),
        None => LeafStep::Field((*step).to_owned()),
    };
    LeafPath(steps.iter().map(step).collect())
}

/// A column holding `now` for `entity`, over a level that held `below`.
pub(super) fn column(
    component: &str,
    steps: &[&str],
    entity: PersistentId,
    below: &Record,
    now: Record,
) -> TraitColumn {
    TraitColumn {
        component: component.to_owned(),
        path: path(steps),
        rows: vec![entity],
        below: vec![Digest::of(below)],
        values: vec![now],
        was: Vec::new(),
    }
}

/// The column of `sheet` holding the values of `component` at `place`, as a report names it.
pub(super) fn trait_mut<'s>(
    sheet: &'s mut Sheet,
    component: &str,
    place: &str,
) -> &'s mut TraitColumn {
    let held: Vec<String> = sheet
        .traits
        .iter()
        .map(|column| format!("{}: {}", column.component, column.path))
        .collect();
    sheet
        .traits
        .iter_mut()
        .find(|column| column.component == component && column.path.to_string() == place)
        .unwrap_or_else(|| panic!("no column of `{component}` at `{place}` among {held:?}"))
}

/// The records of whole components a sheet holds.
pub(super) fn wholes(sheet: &Sheet) -> [&SceneRecord; 3] {
    [&sheet.drawn, &sheet.added, &sheet.witnesses]
}

/// Every component `sheet` names, wherever it names it.
pub(super) fn names_in(sheet: &Sheet) -> BTreeSet<&str> {
    let columns = sheet.traits.iter().map(|column| column.component.as_str());
    let pages = wholes(sheet)
        .into_iter()
        .flat_map(|record| &record.pages)
        .flat_map(|page| page.components.iter().map(String::as_str));
    let removed = sheet
        .removed
        .iter()
        .flat_map(|entry| entry.components.iter().map(String::as_str));
    columns.chain(pages).chain(removed).collect()
}

/// Whether any part of `sheet` speaks of `entity`.
pub(super) fn touches(sheet: &Sheet, entity: PersistentId) -> bool {
    sheet
        .traits
        .iter()
        .any(|column| column.rows.contains(&entity))
        || wholes(sheet).into_iter().any(|record| {
            record.entities.contains(&entity)
                || record.pages.iter().any(|page| page.rows.contains(&entity))
        })
        || sheet.removed.iter().any(|entry| entry.entity == entity)
        || sheet.erased.contains(&entity)
        || sheet
            .orders
            .iter()
            .flat_map(|order| &order.placed)
            .any(|placed| placed.child == entity)
}

/// Renames the component `from` to `to` wherever `sheet` names it, returning how many times.
pub(super) fn rename_component_in(sheet: &mut Sheet, from: &str, to: &str) -> usize {
    let mut renamed = 0;
    let columns = sheet.traits.iter_mut().map(|column| &mut column.component);
    let removed = sheet
        .removed
        .iter_mut()
        .flat_map(|entry| entry.components.iter_mut());
    for name in columns.chain(removed) {
        if name == from {
            *name = to.to_owned();
            renamed += 1;
        }
    }
    for record in [&mut sheet.drawn, &mut sheet.added, &mut sheet.witnesses] {
        renamed += rename_component(record, from, to);
    }
    renamed
}

/// Renames every field `from` in `value`, at any depth, to `to`, returning how many.
pub(super) fn rename_fields(value: &mut Record, from: &str, to: &str) -> usize {
    let among = |fields: &mut Vec<(RecordName, Record)>| {
        let mut renamed = 0;
        for (name, value) in fields {
            if name == from {
                *name = to.into();
                renamed += 1;
            }
            renamed += rename_fields(value, from, to);
        }
        renamed
    };
    match value {
        Record::Struct { fields, .. } => among(fields),
        Record::Variant { payload, .. } => match payload {
            VariantPayload::Struct(fields) => among(fields),
            VariantPayload::Newtype(inner) => rename_fields(inner, from, to),
            _ => 0,
        },
        Record::Some(inner) | Record::Newtype { value: inner, .. } => {
            rename_fields(inner, from, to)
        }
        Record::Seq(items) => items
            .iter_mut()
            .map(|item| rename_fields(item, from, to))
            .sum(),
        _ => 0,
    }
}

/// Renames the field `from` of `component` to `to` in the paths and the values
/// of `sheet`, returning how many times.
pub(super) fn rename_field_in(sheet: &mut Sheet, component: &str, from: &str, to: &str) -> usize {
    let mut renamed = 0;
    for column in &mut sheet.traits {
        if column.component != component {
            continue;
        }
        for step in &mut column.path.0 {
            if *step == LeafStep::Field(from.to_owned()) {
                *step = LeafStep::Field(to.to_owned());
                renamed += 1;
            }
        }
        for value in column.values.iter_mut().chain(&mut column.was) {
            renamed += rename_fields(value, from, to);
        }
    }
    for record in [&mut sheet.drawn, &mut sheet.added, &mut sheet.witnesses] {
        for page in &mut record.pages {
            for (name, cells) in page.components.iter().zip(&mut page.columns) {
                if name == component {
                    for cell in cells {
                        renamed += rename_fields(cell, from, to);
                    }
                }
            }
        }
    }
    renamed
}
