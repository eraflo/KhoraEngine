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

//! [`CollectStruct`], the fields of a struct or a struct variant.

use khora_core::ecs::entity::EntityId;
use serde::ser::{self, Serialize};

use super::writer::{variant_record, Writer};
use crate::scene::record::{Record, RecordError, RecordName, VariantPayload, ENTITY_NAME};

/// What a named-field collection becomes once complete.
pub(super) enum StructShape {
    Struct(&'static str),
    Variant(&'static str, &'static str),
}

/// Collects the fields of a struct or a struct variant.
pub(super) struct CollectStruct<'a, 'r> {
    writer: &'a mut Writer<'r>,
    fields: Vec<(RecordName, Record)>,
    shape: StructShape,
}

impl<'a, 'r> CollectStruct<'a, 'r> {
    pub(super) fn new(writer: &'a mut Writer<'r>, len: usize, shape: StructShape) -> Self {
        Self {
            writer,
            fields: Vec::with_capacity(len.min(1024)),
            shape,
        }
    }

    fn push<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), RecordError> {
        let value = self.writer.nested(value)?;
        self.fields.push((RecordName::fixed(key), value));
        Ok(())
    }

    fn finish(self) -> Result<Record, RecordError> {
        match self.shape {
            StructShape::Struct(name) if name == ENTITY_NAME => {
                let entity = entity_from(&self.fields)?;
                Ok(Record::Entity(self.writer.references.write_entity(entity)))
            }
            StructShape::Struct(name) => Ok(Record::Struct {
                name: RecordName::fixed(name),
                fields: self.fields,
            }),
            StructShape::Variant(name, variant) => Ok(variant_record(
                name,
                variant,
                VariantPayload::Struct(self.fields),
            )),
        }
    }
}

impl ser::SerializeStruct for CollectStruct<'_, '_> {
    type Ok = Record;
    type Error = RecordError;
    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), RecordError> {
        self.push(key, value)
    }
    fn end(self) -> Result<Record, RecordError> {
        self.finish()
    }
}

impl ser::SerializeStructVariant for CollectStruct<'_, '_> {
    type Ok = Record;
    type Error = RecordError;
    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), RecordError> {
        self.push(key, value)
    }
    fn end(self) -> Result<Record, RecordError> {
        self.finish()
    }
}

/// Returns the entity whose two numbers were just written.
fn entity_from(fields: &[(RecordName, Record)]) -> Result<EntityId, RecordError> {
    let number = |wanted: &str| -> Result<u32, RecordError> {
        fields
            .iter()
            .find(|(name, _)| name == wanted)
            .and_then(|(_, value)| match value {
                Record::U64(n) => u32::try_from(*n).ok(),
                _ => None,
            })
            .ok_or_else(|| RecordError(format!("an entity id without its `{wanted}`")))
    };
    Ok(EntityId {
        index: number("index")?,
        generation: number("generation")?,
    })
}
