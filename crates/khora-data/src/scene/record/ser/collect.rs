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

//! [`Collect`], the elements of a sequence, a tuple, a tuple struct or a tuple variant.

use serde::ser::{self, Serialize};

use super::writer::{variant_record, Writer};
use crate::scene::record::{Record, RecordError, RecordName, VariantPayload};

/// What a positional collection becomes once complete.
pub(super) enum Shape {
    Seq,
    TupleStruct(&'static str),
    Variant(&'static str, &'static str),
}

/// Collects the elements of a sequence, tuple, tuple struct or tuple variant.
pub(super) struct Collect<'a, 'r> {
    writer: &'a mut Writer<'r>,
    items: Vec<Record>,
    shape: Shape,
}

impl<'a, 'r> Collect<'a, 'r> {
    pub(super) fn new(writer: &'a mut Writer<'r>, len: Option<usize>, shape: Shape) -> Self {
        Self {
            writer,
            // A length hint is a claim, not a promise: capped, so a lying one
            // cannot ask for an allocation before a single element exists.
            items: Vec::with_capacity(len.unwrap_or(0).min(1024)),
            shape,
        }
    }

    fn push<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), RecordError> {
        let item = self.writer.nested(value)?;
        self.items.push(item);
        Ok(())
    }

    fn finish(self) -> Record {
        match self.shape {
            Shape::Seq => Record::Seq(self.items),
            Shape::TupleStruct(name) => Record::TupleStruct {
                name: RecordName::fixed(name),
                fields: self.items,
            },
            Shape::Variant(name, variant) => {
                variant_record(name, variant, VariantPayload::Tuple(self.items))
            }
        }
    }
}

impl ser::SerializeSeq for Collect<'_, '_> {
    type Ok = Record;
    type Error = RecordError;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), RecordError> {
        self.push(value)
    }
    fn end(self) -> Result<Record, RecordError> {
        Ok(self.finish())
    }
}

impl ser::SerializeTuple for Collect<'_, '_> {
    type Ok = Record;
    type Error = RecordError;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), RecordError> {
        self.push(value)
    }
    fn end(self) -> Result<Record, RecordError> {
        Ok(self.finish())
    }
}

impl ser::SerializeTupleStruct for Collect<'_, '_> {
    type Ok = Record;
    type Error = RecordError;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), RecordError> {
        self.push(value)
    }
    fn end(self) -> Result<Record, RecordError> {
        Ok(self.finish())
    }
}

impl ser::SerializeTupleVariant for Collect<'_, '_> {
    type Ok = Record;
    type Error = RecordError;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), RecordError> {
        self.push(value)
    }
    fn end(self) -> Result<Record, RecordError> {
        Ok(self.finish())
    }
}
