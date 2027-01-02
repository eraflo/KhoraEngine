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

//! [`Writer`], the serializer every nested value of a record is written through.

use khora_core::asset::AssetUUID;
use serde::ser::{self, Serialize};

use super::collect::{Collect, Shape};
use super::collect_map::CollectMap;
use super::collect_struct::{CollectStruct, StructShape};
use super::ReferenceWriter;
use crate::scene::record::{
    OwnRecord, Record, RecordError, RecordName, VariantPayload, ASSET_NAME, MAX_DEPTH,
    OWN_RECORD_NAME, SESSION_ONLY_NAME,
};

/// The serializer: what every nested value is written through.
pub(super) struct Writer<'r> {
    pub(super) references: &'r mut dyn ReferenceWriter,
    /// How many values deep the current one sits.
    pub(super) depth: usize,
    /// Whether this writer asks a value for its own record.
    pub(super) own_record: bool,
}

impl Writer<'_> {
    /// Writes a value one level deeper, refusing a nesting no real value has —
    /// a self-referencing structure would otherwise exhaust the stack.
    pub(super) fn nested<T: Serialize + ?Sized>(
        &mut self,
        value: &T,
    ) -> Result<Record, RecordError> {
        if self.depth >= MAX_DEPTH {
            return Err(RecordError(format!(
                "a value nests deeper than {MAX_DEPTH} levels"
            )));
        }
        self.depth += 1;
        let written = value.serialize(&mut *self);
        self.depth -= 1;
        written
    }

    /// Writes a value that hands its own record: asked again through a writer
    /// that says it is human-readable, it answers with the record whole.
    fn own_record<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<Record, RecordError> {
        let mut asking = Writer {
            references: &mut *self.references,
            depth: self.depth,
            own_record: true,
        };
        let image = value.serialize(&mut asking)?;
        OwnRecord::from_image(&image)
    }
}

impl<'a, 'r> ser::Serializer for &'a mut Writer<'r> {
    type Ok = Record;
    type Error = RecordError;
    type SerializeSeq = Collect<'a, 'r>;
    type SerializeTuple = Collect<'a, 'r>;
    type SerializeTupleStruct = Collect<'a, 'r>;
    type SerializeTupleVariant = Collect<'a, 'r>;
    type SerializeMap = CollectMap<'a, 'r>;
    type SerializeStruct = CollectStruct<'a, 'r>;
    type SerializeStructVariant = CollectStruct<'a, 'r>;

    /// A save is not for people to read in this form; saying so makes types
    /// with two forms (a uuid as text or as bytes) pick the compact one.
    ///
    /// A value asked for its own record is told the writer is human-readable.
    fn is_human_readable(&self) -> bool {
        self.own_record
    }

    fn serialize_bool(self, v: bool) -> Result<Record, RecordError> {
        Ok(Record::Bool(v))
    }
    fn serialize_i8(self, v: i8) -> Result<Record, RecordError> {
        Ok(Record::I64(v.into()))
    }
    fn serialize_i16(self, v: i16) -> Result<Record, RecordError> {
        Ok(Record::I64(v.into()))
    }
    fn serialize_i32(self, v: i32) -> Result<Record, RecordError> {
        Ok(Record::I64(v.into()))
    }
    fn serialize_i64(self, v: i64) -> Result<Record, RecordError> {
        Ok(Record::I64(v))
    }
    fn serialize_u8(self, v: u8) -> Result<Record, RecordError> {
        Ok(Record::U64(v.into()))
    }
    fn serialize_u16(self, v: u16) -> Result<Record, RecordError> {
        Ok(Record::U64(v.into()))
    }
    fn serialize_u32(self, v: u32) -> Result<Record, RecordError> {
        Ok(Record::U64(v.into()))
    }
    fn serialize_u64(self, v: u64) -> Result<Record, RecordError> {
        Ok(Record::U64(v))
    }
    fn serialize_f32(self, v: f32) -> Result<Record, RecordError> {
        Ok(Record::F32(v))
    }
    fn serialize_f64(self, v: f64) -> Result<Record, RecordError> {
        Ok(Record::F64(v))
    }
    fn serialize_char(self, v: char) -> Result<Record, RecordError> {
        Ok(Record::Char(v))
    }
    fn serialize_str(self, v: &str) -> Result<Record, RecordError> {
        Ok(Record::Str(v.to_owned()))
    }
    fn serialize_bytes(self, v: &[u8]) -> Result<Record, RecordError> {
        Ok(Record::Bytes(v.to_vec()))
    }
    fn serialize_none(self) -> Result<Record, RecordError> {
        Ok(Record::None)
    }
    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<Record, RecordError> {
        Ok(Record::Some(Box::new(self.nested(value)?)))
    }
    fn serialize_unit(self) -> Result<Record, RecordError> {
        Ok(Record::Unit)
    }
    fn serialize_unit_struct(self, name: &'static str) -> Result<Record, RecordError> {
        Ok(Record::UnitStruct {
            name: RecordName::fixed(name),
        })
    }
    fn serialize_unit_variant(
        self,
        name: &'static str,
        _index: u32,
        variant: &'static str,
    ) -> Result<Record, RecordError> {
        Ok(variant_record(name, variant, VariantPayload::Unit))
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        name: &'static str,
        value: &T,
    ) -> Result<Record, RecordError> {
        if name == OWN_RECORD_NAME {
            return self.own_record(value);
        }
        if name == SESSION_ONLY_NAME {
            self.references.write_session_only();
            return self.nested(value);
        }
        let inner = self.nested(value)?;
        if name == ASSET_NAME {
            return asset_from(inner);
        }
        Ok(Record::Newtype {
            name: RecordName::fixed(name),
            value: Box::new(inner),
        })
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        name: &'static str,
        _index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<Record, RecordError> {
        let inner = self.nested(value)?;
        Ok(variant_record(
            name,
            variant,
            VariantPayload::Newtype(Box::new(inner)),
        ))
    }
    fn serialize_seq(self, len: Option<usize>) -> Result<Collect<'a, 'r>, RecordError> {
        Ok(Collect::new(self, len, Shape::Seq))
    }
    fn serialize_tuple(self, len: usize) -> Result<Collect<'a, 'r>, RecordError> {
        Ok(Collect::new(self, Some(len), Shape::Seq))
    }
    fn serialize_tuple_struct(
        self,
        name: &'static str,
        len: usize,
    ) -> Result<Collect<'a, 'r>, RecordError> {
        Ok(Collect::new(self, Some(len), Shape::TupleStruct(name)))
    }
    fn serialize_tuple_variant(
        self,
        name: &'static str,
        _index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Collect<'a, 'r>, RecordError> {
        Ok(Collect::new(self, Some(len), Shape::Variant(name, variant)))
    }
    fn serialize_map(self, len: Option<usize>) -> Result<CollectMap<'a, 'r>, RecordError> {
        Ok(CollectMap {
            writer: self,
            entries: Vec::with_capacity(len.unwrap_or(0)),
            key: None,
        })
    }
    fn serialize_struct(
        self,
        name: &'static str,
        len: usize,
    ) -> Result<CollectStruct<'a, 'r>, RecordError> {
        Ok(CollectStruct::new(self, len, StructShape::Struct(name)))
    }
    fn serialize_struct_variant(
        self,
        name: &'static str,
        _index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<CollectStruct<'a, 'r>, RecordError> {
        Ok(CollectStruct::new(
            self,
            len,
            StructShape::Variant(name, variant),
        ))
    }
}

/// Returns the record of variant `variant` of the enum `enum_name`, carrying `payload`.
pub(super) fn variant_record(
    enum_name: &'static str,
    variant: &'static str,
    payload: VariantPayload,
) -> Record {
    Record::Variant {
        enum_name: RecordName::fixed(enum_name),
        variant: RecordName::fixed(variant),
        payload,
    }
}

/// Builds an asset reference from the sixteen bytes its identity serialized as.
fn asset_from(inner: Record) -> Result<Record, RecordError> {
    let bytes = match inner {
        Record::Bytes(bytes) => bytes,
        other => {
            return Err(RecordError(format!(
                "an asset identity serialized as {other:?}, not as its sixteen bytes"
            )))
        }
    };
    let bytes: [u8; 16] = bytes
        .try_into()
        .map_err(|_| RecordError("an asset identity is not sixteen bytes".to_owned()))?;
    Ok(Record::Asset(AssetUUID::from_bytes(bytes)))
}
