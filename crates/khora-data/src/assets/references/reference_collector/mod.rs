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

//! [`ReferenceCollector`], the serializer that lists the asset references a
//! value writes, and writes nothing.

mod walk_error;

use std::fmt;

use khora_core::asset::{AssetKind, AssetUUID, NamedAsset};
use serde::ser::{self, Serialize};

use crate::scene::record::{ASSET_VARIANT, MADE_VARIANT, OWN_RECORD_NAME};
use walk_error::WalkError;

/// Walks a value through serde, as a save writes it, and appends each asset
/// reference it meets to `out`.
///
/// It says it is not human-readable, so a reference writes its compact form:
/// a newtype named [`OWN_RECORD_NAME`] holding an enum named for the kind,
/// whose variant is the form and whose payload the uuid. A local form is
/// asked for its uuid by a payload serializer that says it is human-readable
/// (see `ecs/components/asset_ref/snapshot.rs`). Everything else is walked and
/// dropped; nothing is allocated.
pub(super) struct ReferenceCollector<'o> {
    out: &'o mut Vec<NamedAsset>,
    /// What the value being serialized is to the collector.
    at: At,
}

impl<'o> ReferenceCollector<'o> {
    /// Returns a collector of the references of a whole value, into `out`.
    pub(super) fn new(out: &'o mut Vec<NamedAsset>) -> Self {
        Self { out, at: At::Value }
    }

    /// Returns a collector of the value nested at `at`, into the same list.
    fn nested(&mut self, at: At) -> ReferenceCollector<'_> {
        ReferenceCollector {
            out: &mut *self.out,
            at,
        }
    }
}

impl ser::Serializer for &mut ReferenceCollector<'_> {
    type Ok = ();
    type Error = WalkError;
    type SerializeSeq = Self;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = Self;
    type SerializeStruct = Self;
    type SerializeStructVariant = Self;

    /// A reference writes its compact form; only its local source's payload
    /// is told otherwise, and answers with its uuid.
    fn is_human_readable(&self) -> bool {
        matches!(self.at, At::Identity { local: true, .. })
    }

    fn serialize_bool(self, _: bool) -> Walked {
        Ok(())
    }
    fn serialize_i8(self, _: i8) -> Walked {
        Ok(())
    }
    fn serialize_i16(self, _: i16) -> Walked {
        Ok(())
    }
    fn serialize_i32(self, _: i32) -> Walked {
        Ok(())
    }
    fn serialize_i64(self, _: i64) -> Walked {
        Ok(())
    }
    fn serialize_i128(self, _: i128) -> Walked {
        Ok(())
    }
    fn serialize_u8(self, _: u8) -> Walked {
        Ok(())
    }
    fn serialize_u16(self, _: u16) -> Walked {
        Ok(())
    }
    fn serialize_u32(self, _: u32) -> Walked {
        Ok(())
    }
    fn serialize_u64(self, _: u64) -> Walked {
        Ok(())
    }
    fn serialize_u128(self, _: u128) -> Walked {
        Ok(())
    }
    fn serialize_f32(self, _: f32) -> Walked {
        Ok(())
    }
    fn serialize_f64(self, _: f64) -> Walked {
        Ok(())
    }
    fn serialize_char(self, _: char) -> Walked {
        Ok(())
    }
    fn serialize_str(self, _: &str) -> Walked {
        Ok(())
    }
    /// Never formats the value: text names no asset.
    fn collect_str<T: fmt::Display + ?Sized>(self, _: &T) -> Walked {
        Ok(())
    }

    /// The sixteen bytes of the uuid a reference's form names, where one is due.
    fn serialize_bytes(self, bytes: &[u8]) -> Walked {
        if let At::Identity { kind, .. } = self.at {
            let bytes: [u8; 16] = bytes
                .try_into()
                .map_err(|_| WalkError("an asset reference names no uuid".to_owned()))?;
            self.out.push(NamedAsset {
                uuid: AssetUUID::from_bytes(bytes),
                kind,
            });
        }
        Ok(())
    }

    fn serialize_none(self) -> Walked {
        Ok(())
    }
    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Walked {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Walked {
        Ok(())
    }
    fn serialize_unit_struct(self, _: &'static str) -> Walked {
        Ok(())
    }
    fn serialize_unit_variant(self, _: &'static str, _: u32, _: &'static str) -> Walked {
        Ok(())
    }

    /// A reference's own record is entered; any other newtype is walked through.
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        name: &'static str,
        value: &T,
    ) -> Walked {
        match self.at {
            At::Value if name == OWN_RECORD_NAME => value.serialize(&mut self.nested(At::Form)),
            _ => value.serialize(self),
        }
    }

    /// Inside a reference, the variant is its form and the enum names its kind.
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        name: &'static str,
        _: u32,
        variant: &'static str,
        value: &T,
    ) -> Walked {
        let At::Form = self.at else {
            return value.serialize(self);
        };
        let Some(kind) = AssetKind::named(name) else {
            return Err(WalkError(format!(
                "an asset reference to `{name}`, a kind no registration declares"
            )));
        };
        let local = variant != ASSET_VARIANT && variant != MADE_VARIANT;
        value.serialize(&mut self.nested(At::Identity { kind, local }))
    }

    fn serialize_seq(self, _: Option<usize>) -> Result<Self, WalkError> {
        Ok(self)
    }
    fn serialize_tuple(self, _: usize) -> Result<Self, WalkError> {
        Ok(self)
    }
    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Self, WalkError> {
        Ok(self)
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self, WalkError> {
        Ok(self)
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self, WalkError> {
        Ok(self)
    }
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self, WalkError> {
        Ok(self)
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self, WalkError> {
        Ok(self)
    }
}

impl ser::SerializeSeq for &mut ReferenceCollector<'_> {
    type Ok = ();
    type Error = WalkError;

    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Walked {
        value.serialize(&mut **self)
    }
    fn end(self) -> Walked {
        Ok(())
    }
}

impl ser::SerializeTuple for &mut ReferenceCollector<'_> {
    type Ok = ();
    type Error = WalkError;

    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Walked {
        value.serialize(&mut **self)
    }
    fn end(self) -> Walked {
        Ok(())
    }
}

impl ser::SerializeTupleStruct for &mut ReferenceCollector<'_> {
    type Ok = ();
    type Error = WalkError;

    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Walked {
        value.serialize(&mut **self)
    }
    fn end(self) -> Walked {
        Ok(())
    }
}

impl ser::SerializeTupleVariant for &mut ReferenceCollector<'_> {
    type Ok = ();
    type Error = WalkError;

    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Walked {
        value.serialize(&mut **self)
    }
    fn end(self) -> Walked {
        Ok(())
    }
}

impl ser::SerializeMap for &mut ReferenceCollector<'_> {
    type Ok = ();
    type Error = WalkError;

    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Walked {
        key.serialize(&mut **self)
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Walked {
        value.serialize(&mut **self)
    }
    fn end(self) -> Walked {
        Ok(())
    }
}

impl ser::SerializeStruct for &mut ReferenceCollector<'_> {
    type Ok = ();
    type Error = WalkError;

    fn serialize_field<T: Serialize + ?Sized>(&mut self, _: &'static str, value: &T) -> Walked {
        value.serialize(&mut **self)
    }
    fn end(self) -> Walked {
        Ok(())
    }
}

impl ser::SerializeStructVariant for &mut ReferenceCollector<'_> {
    type Ok = ();
    type Error = WalkError;

    fn serialize_field<T: Serialize + ?Sized>(&mut self, _: &'static str, value: &T) -> Walked {
        value.serialize(&mut **self)
    }
    fn end(self) -> Walked {
        Ok(())
    }
}

/// Where in a value the collector is.
#[derive(Clone, Copy)]
enum At {
    /// Any value: only a reference's own record is looked into.
    Value,
    /// Inside a reference: the enum naming its kind and its form.
    Form,
    /// The payload of a reference's form: the uuid it names, as `kind`.
    ///
    /// `local` when the form is a local source, which is asked for its uuid.
    Identity { kind: AssetKind, local: bool },
}

/// The result of walking one value.
type Walked = Result<(), WalkError>;

#[cfg(test)]
mod tests;
