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

mod locals;
mod walk_error;

use std::fmt;

use khora_core::asset::{AssetKind, AssetUUID, NamedAsset, ReferenceForm};
use serde::ser::{self, Serialize};

use super::LocalPayload;
use crate::assets::{AssetStore, AssetValueRegistration, LocalSourceRegistration, Restores};
use crate::scene::record::{ASSET_VARIANT, MADE_VARIANT, OWN_RECORD_NAME};
use locals::Locals;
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
    /// What becomes of each local source met.
    locals: Locals<'o>,
    /// What the value being serialized is to the collector.
    at: At,
}

impl<'o> ReferenceCollector<'o> {
    /// Returns a collector of the references of a whole value, into `out`.
    pub(super) fn new(out: &'o mut Vec<NamedAsset>) -> Self {
        Self {
            out,
            locals: Locals::Listed,
            at: At::Value,
        }
    }

    /// Returns a collector of the references of a whole value, into `out`,
    /// building into `store` each local source it lacks.
    pub(super) fn building(out: &'o mut Vec<NamedAsset>, store: &'o AssetStore) -> Self {
        Self {
            out,
            locals: Locals::Built(store),
            at: At::Value,
        }
    }

    /// Returns a collector of the references of a whole value, into `out`,
    /// keeping each local source met into `kept`, as bytes.
    pub(super) fn keeping(out: &'o mut Vec<NamedAsset>, kept: &'o mut Vec<LocalPayload>) -> Self {
        Self {
            out,
            locals: Locals::Kept(kept),
            at: At::Value,
        }
    }

    /// Returns a collector of the value nested at `at`, into the same list.
    fn nested(&mut self, at: At) -> ReferenceCollector<'_> {
        ReferenceCollector {
            out: &mut *self.out,
            locals: self.locals.reborrow(),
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
        matches!(
            self.at,
            At::Identity {
                form: ReferenceForm::Local,
                ..
            }
        )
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
        if let At::Identity { kind, form } = self.at {
            let bytes: [u8; 16] = bytes
                .try_into()
                .map_err(|_| WalkError("an asset reference names no uuid".to_owned()))?;
            self.out.push(NamedAsset {
                uuid: AssetUUID::from_bytes(bytes),
                kind,
                form,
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
        let form = match variant {
            ASSET_VARIANT => ReferenceForm::Asset,
            MADE_VARIANT => ReferenceForm::Made,
            _ => ReferenceForm::Local,
        };
        let listed = self.out.len();
        value.serialize(&mut self.nested(At::Identity { kind, form }))?;
        let named = self.out.get(listed).copied();
        if let (ReferenceForm::Local, Some(named)) = (form, named) {
            match &mut self.locals {
                Locals::Listed => {}
                Locals::Built(store) => build_local(store, kind, variant, named.uuid, value),
                Locals::Kept(kept) => match payload_bytes(value) {
                    Ok(bytes) => kept.push(LocalPayload {
                        uuid: named.uuid,
                        kind,
                        variant,
                        bytes,
                    }),
                    Err(error) => {
                        log::warn!(
                            "the `{variant}` {kind} {} could not be kept: {error}",
                            named.uuid
                        )
                    }
                },
            }
        }
        Ok(())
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
    /// The payload of a reference's form: the uuid it names, as `kind`, in `form`.
    ///
    /// A local source is asked for its uuid.
    Identity {
        kind: AssetKind,
        form: ReferenceForm,
    },
}

/// The result of walking one value.
type Walked = Result<(), WalkError>;

/// Builds into `store` the local source `payload` carries, of `kind` and
/// carried by `variant`, unless `store` holds `uuid`.
///
/// The payload is written in its positional form, the bytes a snapshot
/// keeps, and read back by the source's registration. A source that does
/// not build is logged: the reference draws nothing.
fn build_local<T: Serialize + ?Sized>(
    store: &AssetStore,
    kind: AssetKind,
    variant: &str,
    uuid: AssetUUID,
    payload: &T,
) {
    // A copy shed is rebuilt only once a reader asks it back.
    let held = AssetValueRegistration::of_kind(kind).is_some_and(|binding| {
        (binding.holds)(store, uuid)
            || ((binding.is_shed)(store, uuid) && !store.ledger::<Restores>().is_asked(uuid))
    });
    if held {
        return;
    }
    let Some(registration) = LocalSourceRegistration::named(kind, variant) else {
        log::warn!("a `{variant}` {kind} reference has no local source registered to build it");
        return;
    };
    let built = payload_bytes(payload).and_then(|bytes| (registration.publish)(&bytes, store));
    if let Err(error) = built {
        log::warn!("the `{variant}` {kind} {uuid} could not be built: {error}");
    }
}

/// Returns the positional bytes a local source's payload writes, as its registration reads them.
fn payload_bytes<T: Serialize + ?Sized>(payload: &T) -> Result<Vec<u8>, String> {
    // MessagePack is no human-readable format: the payload writes its bytes.
    rmp_serde::to_vec(payload)
        .map_err(|error| error.to_string())
        .and_then(|encoded| {
            rmp_serde::from_slice::<Vec<u8>>(&encoded).map_err(|error| error.to_string())
        })
}

#[cfg(test)]
mod tests;
