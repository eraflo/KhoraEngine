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

//! How a run of the tracer answers each request serde makes of a deserializer.

use khora_core::asset::AssetKind;
use khora_core::script::ASSET_KIND_NAME;
use serde::de::{self, IntoDeserializer, Visitor};

use super::{child, TraceError, Tracer};
use crate::scene::schema::access::{Entry, One, Variant};
use crate::scene::schema::adjacent::Adjacent;
use crate::scene::schema::expecting::{
    expected, reads_unit_variant, ADJACENTLY_TAGGED, INTERNALLY_TAGGED, STRUCT, STRUCT_VARIANT,
};
use crate::scene::schema::{Container, Fields, Format, Key};

/// The owner of a tuple's elements, and of a sequence's.
const TUPLE: Key = ("tuple", "");
const SEQ: Key = ("seq", "");

/// The placeholder lengths a byte string is answered with, in turn: none,
/// then the lengths fixed-size values are made of.
const BYTE_LENGTHS: [usize; 9] = [0, 16, 32, 8, 4, 12, 20, 64, 1];

impl<'de> de::Deserializer<'de> for &mut Tracer<'_> {
    type Error = TraceError;

    fn is_human_readable(&self) -> bool {
        false
    }

    /// Writes down a value read by its shape, which only a self-describing input answers.
    ///
    /// Serde's internally tagged enums, untagged enums and flattened fields
    /// read so. The trace answers with a unit. The content of an adjacently
    /// tagged enum's unit variant is read so too, but holds nothing, which a
    /// positional input answers: it is not written down.
    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        if reads_unit_variant(&visitor) {
            self.read_unit_variant = true;
            self.out = Format::Primitive("unit");
            return visitor.visit_unit();
        }
        let expected = expected(&visitor);
        self.unsupported(|| match expected.strip_prefix(INTERNALLY_TAGGED) {
            Some(name) => format!("the internally tagged enum `{name}` (`#[serde(tag = ...)]`)"),
            None => format!(
                "a value read by its shape (`deserialize_any`, expecting {expected}), \
                 such as an untagged enum (`#[serde(untagged)]`) or a flattened field \
                 (`#[serde(flatten)]`)"
            ),
        });
        self.primitive("any", 1);
        visitor.visit_unit()
    }
    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        let choice = self.primitive("bool", 2);
        visitor.visit_bool(choice == 1)
    }
    fn deserialize_i8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        let choice = self.primitive("i8", 3);
        visitor.visit_i8([0, 1, -1][choice])
    }
    fn deserialize_i16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        let choice = self.primitive("i16", 3);
        visitor.visit_i16([0, 1, -1][choice])
    }
    fn deserialize_i32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        let choice = self.primitive("i32", 3);
        visitor.visit_i32([0, 1, -1][choice])
    }
    fn deserialize_i64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        let choice = self.primitive("i64", 3);
        visitor.visit_i64([0, 1, -1][choice])
    }
    fn deserialize_u8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        let choice = self.primitive("u8", 3);
        visitor.visit_u8([0, 1, 255][choice])
    }
    fn deserialize_u16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        let choice = self.primitive("u16", 3);
        visitor.visit_u16([0, 1, 2][choice])
    }
    fn deserialize_u32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        let choice = self.primitive("u32", 3);
        visitor.visit_u32([0, 1, 2][choice])
    }
    fn deserialize_u64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        let choice = self.primitive("u64", 3);
        visitor.visit_u64([0, 1, 2][choice])
    }
    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        let choice = self.primitive("f32", 2);
        visitor.visit_f32([0.0, 1.0][choice])
    }
    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        let choice = self.primitive("f64", 2);
        visitor.visit_f64([0.0, 1.0][choice])
    }
    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        let choice = self.primitive("char", 2);
        visitor.visit_char(['a', '0'][choice])
    }
    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        let choice = self.primitive("string", 3);
        visitor.visit_str(["", "a", "0"][choice])
    }
    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        self.deserialize_str(visitor)
    }
    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        let choice = self.primitive("bytes", BYTE_LENGTHS.len());
        visitor.visit_byte_buf(vec![0; BYTE_LENGTHS[choice]])
    }
    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        self.deserialize_bytes(visitor)
    }
    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        self.primitive("unit", 1);
        visitor.visit_unit()
    }
    /// Answers the first choice of an identifier, and leaves the trace
    /// incomplete: an identifier does not say how many choices it has.
    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        if self.shadow == 0 {
            self.state.identifier_read = true;
        }
        visitor.visit_u32(0)
    }
    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        visitor.visit_unit()
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        let slot = self.slot;
        if self.shadow > 0 {
            self.out = Format::Option(Box::new(Format::Unknown));
            return visitor.visit_none();
        }
        if let Some(inner) = self.state.none_at.get(&slot) {
            self.out = Format::Option(Box::new(inner.clone()));
            return visitor.visit_none();
        }
        let result = self.at(child(slot, ("option", ""), "", 0), |tracer| {
            visitor.visit_some(&mut *tracer)
        });
        let inner = std::mem::replace(&mut self.out, Format::Unknown);
        if matches!(result, Err(TraceError::Recursion)) {
            // The next run answers `None` here, with what this one saw.
            self.state.none_at.insert(slot, inner.clone());
        }
        self.out = Format::Option(Box::new(inner));
        result
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        let mut element = Format::Unknown;
        let slot = child(self.slot, SEQ, "", 0);
        let done = self.shadow > 0;
        let result = visitor.visit_seq(One {
            tracer: &mut *self,
            slot,
            done,
            format: &mut element,
        });
        self.out = Format::Seq(Box::new(element));
        result
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, TraceError> {
        let (result, formats) = self.elements(TUPLE, "", len, &[], visitor);
        self.out = Format::Tuple(formats);
        result
    }

    /// A struct read as a map flattens a field: that is written down.
    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, TraceError> {
        let expected = expected(&visitor);
        if let Some(name) = expected
            .strip_prefix(STRUCT_VARIANT)
            .or_else(|| expected.strip_prefix(STRUCT))
        {
            self.unsupported(|| format!("`{name}`, which flattens a field (`#[serde(flatten)]`)"));
        }
        let slot = self.slot;
        let empty = if self.shadow > 0 {
            Some((Format::Unknown, Format::Unknown))
        } else {
            self.state.empty_at.get(&slot).cloned()
        };
        if let Some((key, value)) = empty {
            let result = visitor.visit_map(Entry {
                tracer: &mut *self,
                slot,
                done: true,
                key: &mut Format::Unknown,
                value: &mut Format::Unknown,
            });
            self.out = Format::Map(Box::new(key), Box::new(value));
            return result;
        }
        let (mut key, mut value) = (Format::Unknown, Format::Unknown);
        let result = visitor.visit_map(Entry {
            tracer: &mut *self,
            slot,
            done: false,
            key: &mut key,
            value: &mut value,
        });
        if matches!(result, Err(TraceError::Recursion)) {
            // The next run answers an empty map here, with what this one saw.
            self.state
                .empty_at
                .insert(slot, (key.clone(), value.clone()));
        }
        self.out = Format::Map(Box::new(key), Box::new(value));
        result
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, TraceError> {
        let key = key::<V>(name);
        if self.shadow == 0 {
            self.state.containers.insert(key, Container::Unit);
        }
        self.out = Format::Named(key);
        visitor.visit_unit()
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, TraceError> {
        if name == ASSET_KIND_NAME {
            // An asset kind is written as its name, which only a registered
            // kind's satisfies: answered with one.
            self.out = Format::Primitive("string");
            let kind = AssetKind::all()
                .into_iter()
                .next()
                .ok_or_else(|| TraceError::Message("no asset kind is registered".to_owned()))?;
            return visitor.visit_newtype_struct(kind.name().into_deserializer());
        }
        let key = key::<V>(name);
        let entered = self.enter(key)?;
        let slot = child(self.slot, key, "", 0);
        let result = self.at(slot, |tracer| visitor.visit_newtype_struct(&mut *tracer));
        let inner = std::mem::replace(&mut self.out, Format::Unknown);
        let traced = result.is_ok().then(|| Container::Tuple(vec![inner]));
        self.leave(key, entered, traced);
        result
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, TraceError> {
        let key = key::<V>(name);
        let entered = self.enter(key)?;
        let (result, formats) = self.elements(key, "", len, &[], visitor);
        let traced = result.is_ok().then_some(Container::Tuple(formats));
        self.leave(key, entered, traced);
        result
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, TraceError> {
        let key = key::<V>(name);
        if fields.len() == 2 && expected(&visitor).starts_with(ADJACENTLY_TAGGED) {
            let result = visitor.visit_map(Adjacent {
                tracer: &mut *self,
                key,
                fields,
                next: 0,
                chosen: None,
            });
            self.out = Format::Named(key);
            return result;
        }
        let entered = self.enter(key)?;
        // `fields` lists the names a struct is read under — older ones
        // included — so the struct may read fewer elements than it lists.
        let (result, formats) = self.elements(key, "", fields.len(), fields, visitor);
        let traced = result.is_ok().then_some(Container::Struct(Fields {
            names: fields,
            formats,
        }));
        self.leave(key, entered, traced);
        result
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, TraceError> {
        let key = key::<V>(name);
        let (index, inside_itself) = self.choose(key, variants)?;
        if !inside_itself {
            self.open_variant(key, index);
        }
        let result = visitor.visit_enum(Variant {
            tracer: &mut *self,
            key,
            index,
            record: !inside_itself,
        });
        if !inside_itself {
            self.close_variant(key, index, &result);
        }
        self.out = Format::Named(key);
        result
    }
}

/// Returns a container's identity: its serde name and the visitor reading it.
fn key<V>(name: &'static str) -> Key {
    (name, std::any::type_name::<V>())
}
