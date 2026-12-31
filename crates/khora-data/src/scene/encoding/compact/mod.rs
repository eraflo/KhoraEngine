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

//! The compact encoding: every name once, values by position.
//!
//! A count is the file's claim, checked against the bytes left before anything is sized from it.
//! See the book: reference/formats.md, "Compact layout".

mod reader;
mod sheet;

use std::cell::Cell;
use std::collections::HashMap;

use reader::{Reader, NAME_BYTES_PER_FILE_BYTE};
use sheet::{read_sheet, write_sheet};

use khora_core::asset::AssetUUID;
use khora_core::ecs::PersistentId;

use super::EncodingError;
use crate::scene::declared::DeclaredRecord;
use crate::scene::declared::{declaration_from_record, declaration_to_record};
use crate::scene::record::{EntityRef, Record, VariantPayload};
use crate::scene::save::Outline;
use crate::scene::save::SaveRecord;
use crate::scene::scene_record::{ImprintRecord, PageRecord, SceneRecord};

/// The layout version this module writes, and the only one it reads.
///
/// See the book: reference/formats.md, "Compact layout".
const VERSION: u8 = 4;

mod tag {
    pub const UNIT: u8 = 0;
    pub const FALSE: u8 = 1;
    pub const TRUE: u8 = 2;
    pub const I64: u8 = 3;
    pub const U64: u8 = 4;
    pub const F32: u8 = 5;
    pub const F64: u8 = 6;
    pub const CHAR: u8 = 7;
    pub const STR: u8 = 8;
    pub const BYTES: u8 = 9;
    pub const NONE: u8 = 10;
    pub const SOME: u8 = 11;
    pub const SEQ: u8 = 12;
    pub const MAP: u8 = 13;
    pub const UNIT_STRUCT: u8 = 14;
    pub const STRUCT: u8 = 15;
    pub const TUPLE_STRUCT: u8 = 16;
    pub const NEWTYPE: u8 = 17;
    pub const VARIANT: u8 = 18;
    pub const ENTITY: u8 = 19;
    pub const OUTSIDE: u8 = 20;
    pub const ASSET: u8 = 21;
    pub const DECIMAL: u8 = 22;

    pub const PAYLOAD_UNIT: u8 = 0;
    pub const PAYLOAD_NEWTYPE: u8 = 1;
    pub const PAYLOAD_TUPLE: u8 = 2;
    pub const PAYLOAD_STRUCT: u8 = 3;
}

/// A struct's or a variant's shape: what its values do not repeat.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Shape {
    /// A struct: its name and its field names, in order.
    Struct { name: u32, fields: Vec<u32> },
    /// An enum variant: the enum's name and the variant's.
    Variant { enum_name: u32, variant: u32 },
}

/// Returns `record` written compactly.
///
/// # Errors
/// A sheet of an imprint links to a stamp.
pub(super) fn encode(record: &SceneRecord) -> Result<Vec<u8>, EncodingError> {
    record.imprints.iter().try_for_each(links_to_nothing)?;
    let mut tables = Tables::default();
    let mut body = Vec::new();
    write_record(&mut tables, &mut body, record);
    write_imprints(&mut tables, &mut body, &record.imprints);
    Ok(tables.finish(&body))
}

/// Writes a game save compactly: one table of names for all its parts.
///
/// See the book: reference/formats.md, "Game save".
///
/// # Errors
/// The save's sheet, or one of an imprint's, links to a stamp.
pub(super) fn encode_save(save: &SaveRecord) -> Result<Vec<u8>, EncodingError> {
    save.sheet.check_links().map_err(error)?;
    save.imprints.iter().try_for_each(links_to_nothing)?;
    let mut tables = Tables::default();
    let mut body = vec![u8::from(save.level.is_some())];
    if let Some(level) = save.level {
        body.extend_from_slice(level.as_bytes());
    }
    write_sheet(&mut tables, &mut body, &save.sheet);
    write_imprints(&mut tables, &mut body, &save.imprints);
    write_outlines(&mut tables, &mut body, &save.outlines);
    Ok(tables.finish(&body))
}

/// Checks that the sheet of `imprint` links to no stamp.
fn links_to_nothing(imprint: &ImprintRecord) -> Result<(), EncodingError> {
    imprint.sheet.check_links().map_err(error)
}

/// Writes a record's entities, its pages, and what they declare; not its imprints.
fn write_record(tables: &mut Tables, out: &mut Vec<u8>, record: &SceneRecord) {
    write_ids(out, &record.entities);
    write_varint(out, record.pages.len() as u64);
    for page in &record.pages {
        write_varint(out, page.components.len() as u64);
        for name in &page.components {
            tables.write_name(out, name);
        }
        write_ids(out, &page.rows);
        // Column by column, as the page stores them.
        for value in page.columns.iter().flatten() {
            tables.write_value(out, value);
        }
    }
    write_declared(tables, out, &record.declared);
}

/// Writes each imprint: its root, its stamp, then its differences.
fn write_imprints(tables: &mut Tables, out: &mut Vec<u8>, imprints: &[ImprintRecord]) {
    write_varint(out, imprints.len() as u64);
    for imprint in imprints {
        write_id(out, imprint.root);
        out.extend_from_slice(imprint.stamp.as_bytes());
        write_sheet(tables, out, &imprint.sheet);
    }
}

/// Writes each outline: its root, its bearers, then the name it travels under if it does.
fn write_outlines(tables: &mut Tables, out: &mut Vec<u8>, outlines: &[Outline]) {
    write_varint(out, outlines.len() as u64);
    for outline in outlines {
        write_id(out, outline.root);
        write_ids(out, &outline.bearers);
        out.push(u8::from(outline.traveller.is_some()));
        if let Some(name) = &outline.traveller {
            tables.write_name(out, name);
        }
    }
}

fn write_declared(tables: &mut Tables, out: &mut Vec<u8>, declared: &[DeclaredRecord]) {
    write_varint(out, declared.len() as u64);
    for declared in declared {
        tables.write_value(out, &declaration_to_record(declared));
    }
}

fn write_id(out: &mut Vec<u8>, id: PersistentId) {
    out.extend_from_slice(&id.to_bits().to_le_bytes());
}

fn write_ids(out: &mut Vec<u8>, ids: &[PersistentId]) {
    write_varint(out, ids.len() as u64);
    ids.iter().for_each(|id| write_id(out, *id));
}

/// The name and shape tables a file is being written with.
#[derive(Default)]
struct Tables {
    symbols: Vec<String>,
    symbol_ids: HashMap<String, u32>,
    shapes: Vec<Shape>,
    shape_ids: HashMap<Shape, u32>,
}

impl Tables {
    /// Returns the file: its version, the tables, then `body`, which refers to them.
    fn finish(self, body: &[u8]) -> Vec<u8> {
        let mut out = vec![VERSION];
        write_varint(&mut out, self.symbols.len() as u64);
        for symbol in &self.symbols {
            write_varint(&mut out, symbol.len() as u64);
            out.extend_from_slice(symbol.as_bytes());
        }
        write_varint(&mut out, self.shapes.len() as u64);
        for shape in &self.shapes {
            match shape {
                Shape::Struct { name, fields } => {
                    out.push(0);
                    write_varint(&mut out, (*name).into());
                    write_varint(&mut out, fields.len() as u64);
                    for field in fields {
                        write_varint(&mut out, (*field).into());
                    }
                }
                Shape::Variant { enum_name, variant } => {
                    out.push(1);
                    write_varint(&mut out, (*enum_name).into());
                    write_varint(&mut out, (*variant).into());
                }
            }
        }
        out.extend_from_slice(body);
        out
    }

    fn write_name(&mut self, out: &mut Vec<u8>, name: &str) {
        let name = self.symbol(name);
        write_varint(out, name.into());
    }

    fn symbol(&mut self, name: &str) -> u32 {
        if let Some(id) = self.symbol_ids.get(name) {
            return *id;
        }
        let id = self.symbols.len() as u32;
        self.symbols.push(name.to_owned());
        self.symbol_ids.insert(name.to_owned(), id);
        id
    }

    fn shape(&mut self, shape: Shape) -> u32 {
        if let Some(id) = self.shape_ids.get(&shape) {
            return *id;
        }
        let id = self.shapes.len() as u32;
        self.shapes.push(shape.clone());
        self.shape_ids.insert(shape, id);
        id
    }

    fn struct_shape(&mut self, name: &str, fields: &[(String, Record)]) -> u32 {
        let name = self.symbol(name);
        let fields = fields.iter().map(|(field, _)| self.symbol(field)).collect();
        self.shape(Shape::Struct { name, fields })
    }

    fn write_value(&mut self, out: &mut Vec<u8>, value: &Record) {
        match value {
            Record::Unit => out.push(tag::UNIT),
            Record::Bool(false) => out.push(tag::FALSE),
            Record::Bool(true) => out.push(tag::TRUE),
            Record::I64(v) => {
                out.push(tag::I64);
                write_varint(out, zigzag(*v));
            }
            Record::U64(v) => {
                out.push(tag::U64);
                write_varint(out, *v);
            }
            Record::F32(v) => {
                out.push(tag::F32);
                out.extend_from_slice(&v.to_le_bytes());
            }
            Record::F64(v) => {
                out.push(tag::F64);
                out.extend_from_slice(&v.to_le_bytes());
            }
            Record::Decimal(v) => {
                out.push(tag::DECIMAL);
                out.extend_from_slice(&v.to_le_bytes());
            }
            Record::Char(v) => {
                out.push(tag::CHAR);
                write_varint(out, u64::from(*v));
            }
            Record::Str(v) => {
                out.push(tag::STR);
                write_varint(out, v.len() as u64);
                out.extend_from_slice(v.as_bytes());
            }
            Record::Bytes(v) => {
                out.push(tag::BYTES);
                write_varint(out, v.len() as u64);
                out.extend_from_slice(v);
            }
            Record::None => out.push(tag::NONE),
            Record::Some(inner) => {
                out.push(tag::SOME);
                self.write_value(out, inner);
            }
            Record::Seq(items) => {
                out.push(tag::SEQ);
                self.write_items(out, items);
            }
            Record::Map(entries) => {
                out.push(tag::MAP);
                write_varint(out, entries.len() as u64);
                for (key, value) in entries {
                    self.write_value(out, key);
                    self.write_value(out, value);
                }
            }
            Record::UnitStruct { name } => {
                out.push(tag::UNIT_STRUCT);
                let name = self.symbol(name);
                write_varint(out, name.into());
            }
            Record::Struct { name, fields } => {
                out.push(tag::STRUCT);
                let shape = self.struct_shape(name, fields);
                write_varint(out, shape.into());
                for (_, value) in fields {
                    self.write_value(out, value);
                }
            }
            Record::TupleStruct { name, fields } => {
                out.push(tag::TUPLE_STRUCT);
                let name = self.symbol(name);
                write_varint(out, name.into());
                self.write_items(out, fields);
            }
            Record::Newtype { name, value } => {
                out.push(tag::NEWTYPE);
                let name = self.symbol(name);
                write_varint(out, name.into());
                self.write_value(out, value);
            }
            Record::Variant {
                enum_name,
                variant,
                payload,
            } => {
                out.push(tag::VARIANT);
                let enum_name = self.symbol(enum_name);
                let variant = self.symbol(variant);
                let shape = self.shape(Shape::Variant { enum_name, variant });
                write_varint(out, shape.into());
                match payload {
                    VariantPayload::Unit => out.push(tag::PAYLOAD_UNIT),
                    VariantPayload::Newtype(inner) => {
                        out.push(tag::PAYLOAD_NEWTYPE);
                        self.write_value(out, inner);
                    }
                    VariantPayload::Tuple(items) => {
                        out.push(tag::PAYLOAD_TUPLE);
                        self.write_items(out, items);
                    }
                    VariantPayload::Struct(fields) => {
                        out.push(tag::PAYLOAD_STRUCT);
                        // The fields' shape, named after nothing: the
                        // variant's own shape already names it.
                        let fields_shape = self.struct_shape("", fields);
                        write_varint(out, fields_shape.into());
                        for (_, value) in fields {
                            self.write_value(out, value);
                        }
                    }
                }
            }
            Record::Entity(EntityRef::Id(id)) => {
                out.push(tag::ENTITY);
                out.extend_from_slice(&id.to_bits().to_le_bytes());
            }
            Record::Entity(EntityRef::Outside) => out.push(tag::OUTSIDE),
            Record::Asset(uuid) => {
                out.push(tag::ASSET);
                out.extend_from_slice(uuid.as_bytes());
            }
        }
    }

    fn write_items(&mut self, out: &mut Vec<u8>, items: &[Record]) {
        write_varint(out, items.len() as u64);
        for item in items {
            self.write_value(out, item);
        }
    }
}

/// Maps signed to unsigned by zig-zag, so small magnitudes stay short as varints
/// (0→0, -1→1, 1→2, -2→3).
fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

/// Returns the inverse of [`zigzag`].
fn unzigzag(v: u64) -> i64 {
    ((v >> 1) as i64) ^ -((v & 1) as i64)
}

/// Appends `v` as a LEB128 varint.
fn write_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

/// Reads a compactly written record.
///
/// # Errors
///
/// A damaged input; never a panic, nor an allocation sized by a count the input does not back.
pub(super) fn decode(bytes: &[u8]) -> Result<SceneRecord, EncodingError> {
    read_file(bytes, |reader, input| {
        let record = read_record(reader, input)?;
        Ok(SceneRecord {
            imprints: read_imprints(reader, input)?,
            ..record
        })
    })
}

/// Reads a compactly written game save, checked as strictly as a record.
pub(super) fn decode_save(bytes: &[u8]) -> Result<SaveRecord, EncodingError> {
    read_file(bytes, |reader, input| {
        Ok(SaveRecord {
            level: read_level(input)?,
            sheet: read_sheet(reader, input)?,
            imprints: read_imprints(reader, input)?,
            outlines: read_outlines(reader, input)?,
        })
    })
}

/// Reads whether a save has a level, then which.
fn read_level(input: &mut Input<'_>) -> Result<Option<AssetUUID>, EncodingError> {
    match input.byte()? {
        0 => Ok(None),
        1 => Ok(Some(AssetUUID::from_bytes(input.array()?))),
        other => Err(error(format!(
            "{other} where a save says if it has a level"
        ))),
    }
}

/// Reads a file's version and tables, then its body with `read`, which must end it.
fn read_file<T>(
    bytes: &[u8],
    read: impl FnOnce(&Reader<'_>, &mut Input<'_>) -> Result<T, EncodingError>,
) -> Result<T, EncodingError> {
    let mut input = Input { bytes, at: 0 };
    let version = input.byte()?;
    if version != VERSION {
        return Err(error(format!(
            "compact layout version {version}, expected {VERSION}"
        )));
    }

    let symbol_count = input.count(1)?;
    let mut symbols = Vec::with_capacity(symbol_count);
    for _ in 0..symbol_count {
        let len = input.count(1)?;
        let text = std::str::from_utf8(input.take(len)?)
            .map_err(|_| error("a name that is not UTF-8".to_owned()))?;
        symbols.push(text.to_owned());
    }

    let shape_count = input.count(2)?;
    let mut shapes = Vec::with_capacity(shape_count);
    for _ in 0..shape_count {
        let shape = match input.byte()? {
            0 => {
                let name = input.symbol(&symbols)?;
                let field_count = input.count(1)?;
                let mut fields = Vec::with_capacity(field_count);
                for _ in 0..field_count {
                    fields.push(input.symbol(&symbols)?);
                }
                DecodedShape::Struct { name, fields }
            }
            1 => DecodedShape::Variant {
                enum_name: input.symbol(&symbols)?,
                variant: input.symbol(&symbols)?,
            },
            other => return Err(error(format!("unknown shape kind {other}"))),
        };
        shapes.push(shape);
    }

    let reader = Reader {
        symbols: &symbols,
        shapes: &shapes,
        names_left: Cell::new(bytes.len().saturating_mul(NAME_BYTES_PER_FILE_BYTE)),
    };
    let read = read(&reader, &mut input)?;
    if input.at != bytes.len() {
        return Err(error(format!(
            "{} byte(s) after the last part",
            bytes.len() - input.at
        )));
    }
    Ok(read)
}

/// Reads what [`write_record`] writes: a record that links to no stamp.
fn read_record(reader: &Reader<'_>, input: &mut Input<'_>) -> Result<SceneRecord, EncodingError> {
    let entities = input.ids()?;
    let page_count = input.count(2)?;
    let mut pages = Vec::with_capacity(page_count);
    for _ in 0..page_count {
        let component_count = input.count(1)?;
        let mut components = Vec::with_capacity(component_count);
        for _ in 0..component_count {
            components.push(reader.name(input.symbol(reader.symbols)?)?);
        }
        let rows = input.ids()?;
        // Every value takes at least a byte: a page whose rows times columns
        // exceed what is left cannot be real.
        if component_count
            .checked_mul(rows.len())
            .is_none_or(|values| values > input.left())
        {
            return Err(error(format!(
                "a page of {} rows by {component_count} columns the file has no room for",
                rows.len()
            )));
        }
        let mut columns = Vec::with_capacity(component_count);
        for _ in 0..component_count {
            let values = reader.values(input, rows.len())?;
            columns.push(values.into_iter().map(Into::into).collect());
        }
        pages.push(PageRecord {
            components,
            rows,
            columns,
        });
    }
    Ok(SceneRecord {
        entities,
        pages,
        imprints: Vec::new(),
        declared: read_declared(reader, input)?,
    })
}

fn read_imprints(
    reader: &Reader<'_>,
    input: &mut Input<'_>,
) -> Result<Vec<ImprintRecord>, EncodingError> {
    // An imprint is a root, a stamp and a byte for its differences at least.
    let count = input.count(8 + 16 + 1)?;
    let mut imprints = Vec::with_capacity(count);
    for _ in 0..count {
        imprints.push(ImprintRecord {
            root: input.id()?,
            stamp: AssetUUID::from_bytes(input.array()?),
            sheet: read_sheet(reader, input)?,
        });
    }
    Ok(imprints)
}

fn read_outlines(
    reader: &Reader<'_>,
    input: &mut Input<'_>,
) -> Result<Vec<Outline>, EncodingError> {
    // An outline is a root, a count and a byte for whether it travels at least.
    let count = input.count(8 + 1 + 1)?;
    let mut outlines = Vec::with_capacity(count);
    for _ in 0..count {
        outlines.push(Outline {
            root: input.id()?,
            bearers: input.ids()?,
            traveller: match input.byte()? {
                0 => None,
                1 => Some(reader.name(input.symbol(reader.symbols)?)?),
                other => {
                    let message = format!("{other} where a save says if an imprint travels");
                    return Err(error(message));
                }
            },
        });
    }
    Ok(outlines)
}

fn read_declared(
    reader: &Reader<'_>,
    input: &mut Input<'_>,
) -> Result<Vec<DeclaredRecord>, EncodingError> {
    // A declaration is a value at least a byte long.
    let count = input.count(1)?;
    (0..count)
        .map(|_| declaration_from_record(&reader.value(input)?).map_err(error))
        .collect()
}

enum DecodedShape {
    Struct { name: usize, fields: Vec<usize> },
    Variant { enum_name: usize, variant: usize },
}

fn error(message: String) -> EncodingError {
    EncodingError(message)
}

struct Input<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Input<'a> {
    fn left(&self) -> usize {
        self.bytes.len() - self.at
    }

    fn byte(&mut self) -> Result<u8, EncodingError> {
        let byte = *self
            .bytes
            .get(self.at)
            .ok_or_else(|| error("the file ends early".to_owned()))?;
        self.at += 1;
        Ok(byte)
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], EncodingError> {
        if len > self.left() {
            return Err(error("the file ends early".to_owned()));
        }
        let taken = &self.bytes[self.at..self.at + len];
        self.at += len;
        Ok(taken)
    }

    fn varint(&mut self) -> Result<u64, EncodingError> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            let bits = u64::from(byte & 0x7f);
            if shift == 63 && bits > 1 {
                return Err(error("a number too large for 64 bits".to_owned()));
            }
            value |= bits << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(error("a number too large for 64 bits".to_owned()))
    }

    /// Reads a count of things each taking at least `each` bytes.
    ///
    /// Refused when the bytes left could not hold that many.
    fn count(&mut self, each: usize) -> Result<usize, EncodingError> {
        let count = self.varint()?;
        let count = usize::try_from(count).map_err(|_| error("a count too large".to_owned()))?;
        if count
            .checked_mul(each)
            .is_none_or(|needed| needed > self.left())
        {
            return Err(error(format!(
                "a count of {count} the file has no room for"
            )));
        }
        Ok(count)
    }

    fn symbol(&mut self, symbols: &[String]) -> Result<usize, EncodingError> {
        let id = usize::try_from(self.varint()?).unwrap_or(usize::MAX);
        if id >= symbols.len() {
            return Err(error(format!("name {id} is not in the name table")));
        }
        Ok(id)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], EncodingError> {
        let mut array = [0; N];
        array.copy_from_slice(self.take(N)?);
        Ok(array)
    }

    fn u64_le(&mut self) -> Result<u64, EncodingError> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    fn id(&mut self) -> Result<PersistentId, EncodingError> {
        self.u64_le().map(PersistentId::from_bits)
    }

    fn ids(&mut self) -> Result<Vec<PersistentId>, EncodingError> {
        let count = self.count(8)?;
        (0..count).map(|_| self.id()).collect()
    }
}
