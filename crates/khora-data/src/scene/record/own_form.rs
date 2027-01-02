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

//! [`OwnForm`], how a record reader hands an asset reference its compact form
//! once the reference names its kind.

use serde::de::{self, Visitor};

use super::de::{Cx, Reader};
use super::reference_form::compact_form;
use super::watch::{Blind, Event};
use super::RecordError;

/// The record of a value that wrote its own record, read as the compact form
/// of an asset reference.
///
/// The reference reads an enum named for its kind: its local source is then
/// read through the registration of that kind and variant, or handed over
/// undecoded when none names it. What that read adapted is noted at the
/// value's node, each at its path within the reference.
pub(super) struct OwnForm<'a, 'c, 'r>(pub(super) Reader<'a, 'c, 'r>);

impl<'de> de::Deserializer<'de> for OwnForm<'_, '_, '_> {
    type Error = RecordError;

    /// Matches the record reader: a reference reads its compact form.
    fn is_human_readable(&self) -> bool {
        false
    }

    /// Refuses a value that is no asset reference: only one writes its own record.
    fn deserialize_any<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value, RecordError> {
        Err(RecordError(
            "a value that wrote its own record reads as an asset reference".to_owned(),
        ))
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, RecordError> {
        let Reader { record, cx, node } = self.0;
        let (form, report) = compact_form(record, name, &mut *cx.references)?;
        for entry in report {
            cx.watch.note(node, Event::Reported(Box::new(entry)));
        }
        let mut blind = Blind;
        let mut cx = Cx {
            references: &mut *cx.references,
            watch: &mut blind,
        };
        de::Deserializer::deserialize_enum(
            Reader {
                record: &form,
                cx: &mut cx,
                node: 0,
            },
            name,
            variants,
            visitor,
        )
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map struct identifier ignored_any
    }
}
