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

//! A sheet, written compactly: a byte says which parts it has, then each part.
//!
//! See the book: reference/formats.md, "Compact layout".

use super::{
    error, read_declared, read_record, write_declared, write_id, write_ids, write_record,
    write_varint, Input, Reader, Tables,
};
use crate::scene::encoding::EncodingError;
use crate::scene::scene_record::is_nothing;
use crate::scene::sheet::{
    ChildOrder, Digest, LeafPath, LeafStep, Placed, Redeclared, RemovedComponents, Sheet,
    TraitColumn,
};
use khora_core::ecs::PersistentId;

/// The parts of a sheet, a bit each, in the order they are written.
mod part {
    pub const TRAITS: u8 = 1 << 0;
    pub const DRAWN: u8 = 1 << 1;
    pub const ADDED: u8 = 1 << 2;
    pub const REMOVED: u8 = 1 << 3;
    pub const ERASED: u8 = 1 << 4;
    pub const ORDERS: u8 = 1 << 5;
    pub const WITNESSES: u8 = 1 << 6;
    /// The declarations, then which of them are newer than the level's.
    pub const DECLARED: u8 = 1 << 7;
}

/// The bytes of a digest.
const DIGEST: usize = 16;

pub(super) fn write_sheet(tables: &mut Tables, out: &mut Vec<u8>, sheet: &Sheet) {
    let parts = [
        (part::TRAITS, sheet.traits.is_empty()),
        (part::DRAWN, is_nothing(&sheet.drawn)),
        (part::ADDED, is_nothing(&sheet.added)),
        (part::REMOVED, sheet.removed.is_empty()),
        (part::ERASED, sheet.erased.is_empty()),
        (part::ORDERS, sheet.orders.is_empty()),
        (part::WITNESSES, is_nothing(&sheet.witnesses)),
        (
            part::DECLARED,
            sheet.declared.is_empty() && sheet.redeclared.is_empty(),
        ),
    ];
    let held = parts
        .iter()
        .filter(|(_, empty)| !empty)
        .fold(0, |held, (part, _)| held | part);
    out.push(held);
    let has = |part: u8| held & part != 0;
    if has(part::TRAITS) {
        write_varint(out, sheet.traits.len() as u64);
        for column in &sheet.traits {
            write_column(tables, out, column);
        }
    }
    if has(part::DRAWN) {
        write_record(tables, out, &sheet.drawn);
    }
    if has(part::ADDED) {
        write_record(tables, out, &sheet.added);
    }
    if has(part::REMOVED) {
        write_varint(out, sheet.removed.len() as u64);
        for removed in &sheet.removed {
            write_id(out, removed.entity);
            write_varint(out, removed.components.len() as u64);
            for name in &removed.components {
                tables.write_name(out, name);
            }
        }
    }
    if has(part::ERASED) {
        write_ids(out, &sheet.erased);
    }
    if has(part::ORDERS) {
        write_varint(out, sheet.orders.len() as u64);
        for order in &sheet.orders {
            write_maybe(out, order.parent);
            write_varint(out, order.placed.len() as u64);
            for place in &order.placed {
                write_id(out, place.child);
                write_maybe(out, place.after);
                write_maybe(out, place.before);
            }
        }
    }
    if has(part::WITNESSES) {
        write_record(tables, out, &sheet.witnesses);
    }
    if has(part::DECLARED) {
        write_declared(tables, out, &sheet.declared);
        write_varint(out, sheet.redeclared.len() as u64);
        for redeclared in &sheet.redeclared {
            tables.write_name(out, &redeclared.component);
            out.extend_from_slice(&redeclared.below.0);
        }
    }
}

/// Reads what [`write_sheet`] writes.
///
/// # Errors
/// A damaged input, as the reading of a record.
pub(super) fn read_sheet(
    reader: &Reader<'_>,
    input: &mut Input<'_>,
) -> Result<Sheet, EncodingError> {
    let held = input.byte()?;
    let has = |part: u8| held & part != 0;
    let mut sheet = Sheet::default();
    if has(part::TRAITS) {
        // A column is a name, a path, rows and a flag, a byte each at least.
        let count = input.count(4)?;
        for _ in 0..count {
            sheet.traits.push(read_column(reader, input)?);
        }
    }
    if has(part::DRAWN) {
        sheet.drawn = read_record(reader, input)?;
    }
    if has(part::ADDED) {
        sheet.added = read_record(reader, input)?;
    }
    if has(part::REMOVED) {
        let count = input.count(8 + 1)?;
        for _ in 0..count {
            let entity = input.id()?;
            let names = input.count(1)?;
            sheet.removed.push(RemovedComponents {
                entity,
                components: (0..names)
                    .map(|_| reader.text(input.symbol(reader.symbols)?))
                    .collect::<Result<_, _>>()?,
            });
        }
    }
    if has(part::ERASED) {
        sheet.erased = input.ids()?;
    }
    if has(part::ORDERS) {
        let count = input.count(2)?;
        for _ in 0..count {
            let parent = read_maybe(input)?;
            let placed = input.count(8 + 1 + 1)?;
            sheet.orders.push(ChildOrder {
                parent,
                placed: (0..placed)
                    .map(|_| {
                        Ok(Placed {
                            child: input.id()?,
                            after: read_maybe(input)?,
                            before: read_maybe(input)?,
                        })
                    })
                    .collect::<Result<_, EncodingError>>()?,
            });
        }
    }
    if has(part::WITNESSES) {
        sheet.witnesses = read_record(reader, input)?;
    }
    if has(part::DECLARED) {
        sheet.declared = read_declared(reader, input)?;
        let count = input.count(1 + DIGEST)?;
        for _ in 0..count {
            sheet.redeclared.push(Redeclared {
                component: reader.text(input.symbol(reader.symbols)?)?,
                below: Digest(input.array()?),
            });
        }
    }
    Ok(sheet)
}

fn write_column(tables: &mut Tables, out: &mut Vec<u8>, column: &TraitColumn) {
    tables.write_name(out, &column.component);
    write_varint(out, column.path.0.len() as u64);
    for step in &column.path.0 {
        let (kind, name) = match step {
            LeafStep::Field(name) => (0, name),
            LeafStep::Variant(name) => (1, name),
        };
        out.push(kind);
        tables.write_name(out, name);
    }
    write_ids(out, &column.rows);
    for digest in &column.below {
        out.extend_from_slice(&digest.0);
    }
    out.push(u8::from(!column.was.is_empty()));
    for value in column.values.iter().chain(&column.was) {
        tables.write_value(out, value);
    }
}

fn read_column(reader: &Reader<'_>, input: &mut Input<'_>) -> Result<TraitColumn, EncodingError> {
    let component = reader.text(input.symbol(reader.symbols)?)?;
    let steps = input.count(2)?;
    let mut path = LeafPath::default();
    for _ in 0..steps {
        let kind = input.byte()?;
        let name = reader.text(input.symbol(reader.symbols)?)?;
        path.0.push(match kind {
            0 => LeafStep::Field(name),
            1 => LeafStep::Variant(name),
            other => return Err(error(format!("unknown path step {other}"))),
        });
    }
    let rows = input.ids()?;
    // Each row has a digest and a value of a byte at least.
    if rows.len().saturating_mul(DIGEST + 1) > input.left() {
        return Err(error(format!(
            "{} values of `{component}` the file has no room for",
            rows.len()
        )));
    }
    let below = (0..rows.len())
        .map(|_| input.array().map(Digest))
        .collect::<Result<_, _>>()?;
    let has_former = flag(input)?;
    let values = reader.values(input, rows.len())?;
    let mut was = Vec::new();
    if has_former {
        if rows.len() > input.left() {
            return Err(error(format!(
                "{} former values of `{component}` the file has no room for",
                rows.len()
            )));
        }
        was = reader.values(input, rows.len())?;
    }
    Ok(TraitColumn {
        component,
        path,
        rows,
        below,
        values,
        was,
    })
}

/// Writes an entity there may not be: whether there is one, then its id.
fn write_maybe(out: &mut Vec<u8>, id: Option<PersistentId>) {
    out.push(u8::from(id.is_some()));
    if let Some(id) = id {
        write_id(out, id);
    }
}

fn read_maybe(input: &mut Input<'_>) -> Result<Option<PersistentId>, EncodingError> {
    flag(input)?.then(|| input.id()).transpose()
}

fn flag(input: &mut Input<'_>) -> Result<bool, EncodingError> {
    match input.byte()? {
        0 => Ok(false),
        1 => Ok(true),
        other => Err(error(format!("{other} is neither yes nor no"))),
    }
}
