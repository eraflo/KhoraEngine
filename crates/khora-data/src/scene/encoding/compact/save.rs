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

//! A game save, written compactly: what it lies over, its sheet, its imprints, their outlines.
//!
//! See the book: reference/formats.md, "Compact layout".

use khora_core::asset::AssetUUID;

use super::{
    error, links_to_nothing, read_file, read_imprints, read_sheet, write_id, write_ids,
    write_imprints, write_sheet, write_varint, Input, Reader, Tables,
};
use crate::scene::encoding::EncodingError;
use crate::scene::record::Digest;
use crate::scene::save::{Outline, SaveRecord};

/// Writes a game save compactly: one table of names for all its parts.
///
/// See the book: reference/formats.md, "Game save".
///
/// # Errors
/// The save's sheet, or one of an imprint's, links to a stamp.
pub(in crate::scene::encoding) fn encode_save(save: &SaveRecord) -> Result<Vec<u8>, EncodingError> {
    save.sheet.check_links().map_err(error)?;
    save.imprints.iter().try_for_each(links_to_nothing)?;
    let mut tables = Tables::default();
    let mut body = vec![u8::from(save.level.is_some())];
    if let Some(level) = save.level {
        body.extend_from_slice(level.as_bytes());
    }
    body.push(u8::from(save.over.is_some()));
    if let Some(over) = save.over {
        body.extend_from_slice(&over.0);
    }
    write_sheet(&mut tables, &mut body, &save.sheet);
    write_imprints(&mut tables, &mut body, &save.imprints);
    write_outlines(&mut tables, &mut body, &save.outlines);
    Ok(tables.finish(&body))
}

/// Reads a compactly written game save, checked as strictly as a record.
pub(in crate::scene::encoding) fn decode_save(bytes: &[u8]) -> Result<SaveRecord, EncodingError> {
    read_file(bytes, |reader, input| {
        Ok(SaveRecord {
            level: read_level(input)?,
            over: read_over(input)?,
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

/// Reads whether a save says what it was written over, then the digest of it.
fn read_over(input: &mut Input<'_>) -> Result<Option<Digest>, EncodingError> {
    match input.byte()? {
        0 => Ok(None),
        1 => Ok(Some(Digest(input.array()?))),
        other => Err(error(format!(
            "{other} where a save says if it knows what it was written over"
        ))),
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
                1 => Some(reader.text(input.symbol(reader.symbols)?)?),
                other => {
                    let message = format!("{other} where a save says if an imprint travels");
                    return Err(error(message));
                }
            },
        });
    }
    Ok(outlines)
}
