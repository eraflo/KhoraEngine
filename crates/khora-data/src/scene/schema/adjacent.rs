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

//! How the tracer hands an adjacently tagged enum its tag and its content.
//!
//! The enum is read as a map of its tag then its content: serde reads the tag
//! as an enum's variant, which names every variant, so the trace chooses one
//! as it does for any enum. Its content is the variant's payload.

use serde::de::{self, DeserializeSeed, IntoDeserializer, MapAccess, Visitor};

use super::tracer::{child, Choice, TraceError, Tracer};
use super::{Format, Key, Payload};

/// An adjacently tagged enum: its tag, then its content.
pub(super) struct Adjacent<'t, 's> {
    pub(super) tracer: &'t mut Tracer<'s>,
    pub(super) key: Key,
    /// The tag's and the content's field names, in that order.
    pub(super) fields: &'static [&'static str],
    /// How many fields were handed.
    pub(super) next: usize,
    /// The variant the tag chose, and whether the enum is met inside itself.
    pub(super) chosen: Option<(usize, bool)>,
}

impl<'de> MapAccess<'de> for Adjacent<'_, '_> {
    type Error = TraceError;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, TraceError> {
        let Some(field) = self.fields.get(self.next) else {
            return Ok(None);
        };
        self.next += 1;
        seed.deserialize(IntoDeserializer::<TraceError>::into_deserializer(*field))
            .map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(
        &mut self,
        seed: V,
    ) -> Result<V::Value, TraceError> {
        if self.next == 1 {
            return seed.deserialize(Tag {
                tracer: &mut *self.tracer,
                key: self.key,
                chosen: &mut self.chosen,
            });
        }
        let Some((index, inside_itself)) = self.chosen else {
            return Err(de::Error::custom(
                "an adjacently tagged enum's content before its tag",
            ));
        };
        let variant = self.tracer.state.variant_name(self.key, index);
        let slot = child(self.tracer.slot, self.key, variant, 0);
        if !inside_itself {
            self.tracer.open_variant(self.key, index);
        }
        self.tracer.read_unit_variant = false;
        let result = self
            .tracer
            .at(slot, |tracer| seed.deserialize(&mut *tracer));
        let content = std::mem::replace(&mut self.tracer.out, Format::Unknown);
        let unit = std::mem::take(&mut self.tracer.read_unit_variant);
        if !inside_itself {
            if result.is_ok() && self.tracer.shadow == 0 {
                let payload = if unit {
                    Payload::Unit
                } else {
                    Payload::Tuple(vec![content])
                };
                if let Some(progress) = self.tracer.state.enums.get_mut(&self.key) {
                    progress.payloads[index] = Some(payload);
                }
            }
            self.tracer.close_variant(self.key, index, &result);
        }
        result
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.fields.len() - self.next)
    }
}

/// An adjacently tagged enum's tag, read as an enum's variant: the trace chooses it.
struct Tag<'a, 's> {
    tracer: &'a mut Tracer<'s>,
    key: Key,
    chosen: &'a mut Option<(usize, bool)>,
}

impl<'de> de::Deserializer<'de> for Tag<'_, '_> {
    type Error = TraceError;

    /// Refuses a tag read otherwise than as an enum's variant.
    fn deserialize_any<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value, TraceError> {
        Err(de::Error::custom(
            "an adjacently tagged enum's tag is read as the variant of an enum",
        ))
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, TraceError> {
        let (index, inside_itself) = self.tracer.choose(self.key, variants)?;
        *self.chosen = Some((index, inside_itself));
        self.tracer
            .identify(self.key, index, |choice| match choice {
                Choice::At(index) => visitor.visit_enum(index.into_deserializer()),
                Choice::Named(name) => visitor.visit_enum(name.into_deserializer()),
            })
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map struct identifier ignored_any
    }
}
