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

//! [`Digest`], what tells a value from another without holding it.

use crate::scene::record::RecordName;
use khora_core::ecs::PersistentId;
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::value::{EntityRef, Record, VariantPayload};

/// A value's fingerprint, the same in every encoding a build reads it back from.
///
/// It names no type: a type renamed since leaves its values' digests alone.
/// Nor does it say in which order a map was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Digest(pub [u8; 16]);

impl Digest {
    /// Returns the digest of `record`: floats by their bits, integers whatever their width.
    pub fn of(record: &Record) -> Digest {
        let mut form = Form(blake3::Hasher::new());
        form.value(record);
        let mut digest = [0; 16];
        digest.copy_from_slice(&form.0.finalize().as_bytes()[..16]);
        Digest(digest)
    }
}

impl std::fmt::Display for Digest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl Serialize for Digest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Digest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let mut digest = [0; 16];
        let digits: Option<Vec<u32>> = text.chars().map(|digit| digit.to_digit(16)).collect();
        match digits {
            Some(digits) if digits.len() == 2 * digest.len() => {
                for (byte, pair) in digest.iter_mut().zip(digits.chunks_exact(2)) {
                    *byte = (pair[0] << 4 | pair[1]) as u8;
                }
                Ok(Digest(digest))
            }
            _ => Err(D::Error::custom(format!(
                "a digest is 32 hexadecimal digits, not `{text}`"
            ))),
        }
    }
}

/// The tagged form a value is hashed in: each value starts with the tag of its
/// kind, and each list with its length, so no two values share a form.
///
/// The tags are written in files through the digests: a tag never changes.
struct Form(blake3::Hasher);

impl Form {
    fn value(&mut self, record: &Record) {
        match record {
            Record::Unit | Record::UnitStruct { .. } => self.tag(0),
            Record::Bool(value) => {
                self.tag(1);
                self.tag(u8::from(*value));
            }
            Record::I64(value) => self.integer(i128::from(*value)),
            Record::U64(value) => self.integer(i128::from(*value)),
            Record::F32(value) => self.float(f64::from(*value)),
            Record::F64(value) | Record::Decimal(value) => self.float(*value),
            Record::Char(value) => {
                self.tag(4);
                self.0.update(&u32::from(*value).to_le_bytes());
            }
            Record::Str(value) => {
                self.tag(5);
                self.bytes(value.as_bytes());
            }
            Record::Bytes(value) => {
                self.tag(6);
                self.bytes(value);
            }
            Record::None => self.tag(7),
            Record::Some(value) => {
                self.tag(8);
                self.value(value);
            }
            Record::Seq(items) | Record::TupleStruct { fields: items, .. } => {
                self.tag(9);
                self.values(items);
            }
            Record::Map(entries) => {
                self.tag(10);
                self.length(entries.len());
                // A hash map writes its entries in another order each time.
                let mut entries: Vec<[Digest; 2]> = entries
                    .iter()
                    .map(|(key, value)| [Digest::of(key), Digest::of(value)])
                    .collect();
                entries.sort_unstable();
                for entry in entries.iter().flatten() {
                    self.0.update(&entry.0);
                }
            }
            Record::Struct { fields, .. } => {
                self.tag(11);
                self.fields(fields);
            }
            // A newtype is what it wraps, as a sheet looks through it.
            Record::Newtype { value, .. } => self.value(value),
            Record::Variant {
                variant, payload, ..
            } => {
                self.tag(12);
                self.bytes(variant.as_bytes());
                self.payload(payload);
            }
            Record::Entity(reference) => {
                self.tag(13);
                self.reference(reference);
            }
            Record::Asset(uuid) => {
                self.tag(14);
                self.0.update(uuid.as_bytes());
            }
        }
    }

    fn payload(&mut self, payload: &VariantPayload) {
        match payload {
            VariantPayload::Unit => self.tag(0),
            VariantPayload::Newtype(value) => {
                self.tag(1);
                self.value(value);
            }
            VariantPayload::Tuple(items) => {
                self.tag(2);
                self.values(items);
            }
            VariantPayload::Struct(fields) => {
                self.tag(3);
                self.fields(fields);
            }
        }
    }

    fn reference(&mut self, reference: &EntityRef) {
        let id = match reference {
            EntityRef::Id(id) => Some(PersistentId::to_bits(*id)),
            EntityRef::Outside => None,
        };
        self.tag(u8::from(id.is_some()));
        self.0.update(&id.unwrap_or_default().to_le_bytes());
    }

    fn integer(&mut self, value: i128) {
        self.tag(2);
        self.0.update(&value.to_le_bytes());
    }

    fn float(&mut self, value: f64) {
        self.tag(3);
        self.0.update(&value.to_bits().to_le_bytes());
    }

    fn values(&mut self, items: &[Record]) {
        self.length(items.len());
        items.iter().for_each(|item| self.value(item));
    }

    fn fields(&mut self, fields: &[(RecordName, Record)]) {
        self.length(fields.len());
        for (name, value) in fields {
            self.bytes(name.as_bytes());
            self.value(value);
        }
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.length(bytes.len());
        self.0.update(bytes);
    }

    fn length(&mut self, length: usize) {
        self.0.update(&(length as u64).to_le_bytes());
    }

    fn tag(&mut self, tag: u8) {
        self.0.update(&[tag]);
    }
}
