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

mod asset_bytes;
mod cx;
mod reader;

use khora_core::ecs::entity::EntityId;
use serde::de::DeserializeOwned;

use super::watch::{Blind, Watcher};
use super::{EntityRef, Record, RecordError, VariantPayload, MAX_DEPTH};
pub(super) use cx::Cx;
pub(super) use reader::Reader;

/// Turns the references a save kept into entities of the world being loaded,
/// and hears of what only a session can hold.
pub trait ReferenceReader {
    /// Returns the entity `reference` stands for in the world being loaded.
    ///
    /// # Errors
    ///
    /// When `reference` stands for no entity this reader can give.
    fn read_entity(&mut self, reference: EntityRef) -> Result<EntityId, RecordError>;

    /// Notes that the value being read holds what only a session holds (a
    /// reference to a value made in code), at any depth.
    ///
    /// The value is read whole all the same. A load from a file drops such a
    /// value and says so; a load within the session keeps it, and ignores
    /// this, as the default does.
    fn read_session_only(&mut self) {}
}

/// Reads a `T` from `record`, matching fields by name.
///
/// A field the record lacks takes its serde default where the type declares
/// one (`#[serde(default)]`, an `Option`), a field the type does not have is
/// ignored, a renamed one is read through its serde alias, and a number is
/// converted when that loses nothing.
///
/// # Errors
///
/// When the record nests deeper than `MAX_DEPTH`, does not read as a `T`, or holds
/// a reference `references` refuses: an error, never a panic, for a record comes
/// from a file, and a file is input.
pub fn from_record<T: DeserializeOwned>(
    record: &Record,
    references: &mut dyn ReferenceReader,
) -> Result<T, RecordError> {
    read_watched(record, references, &mut Blind)
}

/// Reads as [`from_record`] does, noting what the read did on `watch`.
pub(super) fn read_watched<T: DeserializeOwned>(
    record: &Record,
    references: &mut dyn ReferenceReader,
    watch: &mut dyn Watcher,
) -> Result<T, RecordError> {
    check_depth(record)?;
    let mut cx = Cx { references, watch };
    T::deserialize(Reader {
        record,
        cx: &mut cx,
        node: 0,
    })
}

/// Refuses a record nested deeper than any value the engine persists.
///
/// Checked once, up front and without recursion, so neither the read nor a
/// type that skips what it does not need can be walked into exhausting the
/// stack.
fn check_depth(record: &Record) -> Result<(), RecordError> {
    let mut pending = vec![(record, 0usize)];
    while let Some((record, depth)) = pending.pop() {
        if depth > MAX_DEPTH {
            return Err(RecordError(format!(
                "a record nests deeper than {MAX_DEPTH} levels"
            )));
        }
        let below = depth + 1;
        match record {
            Record::Some(inner) | Record::Newtype { value: inner, .. } => {
                pending.push((inner, below));
            }
            Record::Seq(items) | Record::TupleStruct { fields: items, .. } => {
                pending.extend(items.iter().map(|item| (item, below)));
            }
            Record::Map(entries) => {
                for (key, value) in entries {
                    pending.push((key, below));
                    pending.push((value, below));
                }
            }
            Record::Struct { fields, .. } => {
                pending.extend(fields.iter().map(|(_, value)| (value, below)));
            }
            Record::Variant { payload, .. } => match payload {
                VariantPayload::Unit => {}
                VariantPayload::Newtype(inner) => pending.push((inner, below)),
                VariantPayload::Tuple(items) => {
                    pending.extend(items.iter().map(|item| (item, below)));
                }
                VariantPayload::Struct(fields) => {
                    pending.extend(fields.iter().map(|(_, value)| (value, below)));
                }
            },
            _ => {}
        }
    }
    Ok(())
}
