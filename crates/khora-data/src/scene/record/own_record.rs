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

//! [`OwnRecord`], the record a value writes itself, handed whole through serde.
//!
//! Some values have a record serde's calls cannot spell: an asset reference
//! carrying an inline material writes the record of whichever material it
//! holds. Such a value serializes as a newtype named [`OWN_RECORD_NAME`]. A
//! record writer serializes what the newtype wraps again through a writer that
//! says it is human-readable, and the value answers with its record, as an
//! [`OwnRecord`]. A record reader reads that record itself and hands the value
//! its snapshot's form (`reference_form`). Every other format meets a plain
//! newtype, and the value writes and reads its own compact form there.

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::ecs::PersistentId;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{
    from_record, EntityRef, Record, RecordError, ReferenceReader, ReferenceWriter, VariantPayload,
};

/// The serde name of a value that writes its own record.
pub(crate) const OWN_RECORD_NAME: &str = "khora.OwnRecord";

/// A record handed whole through serde, every name and reference kept.
pub(crate) struct OwnRecord(pub(crate) Record);

impl OwnRecord {
    /// Returns the record an image, as a record writer wrote it, stands for.
    ///
    /// # Errors
    /// When `image` is no record's image.
    pub(super) fn from_image(image: &Record) -> Result<Record, RecordError> {
        from_record::<OwnRecord>(image, &mut PlainData).map(|own| own.0)
    }
}

impl Serialize for OwnRecord {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Image::from(&self.0).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for OwnRecord {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Image::deserialize(deserializer).map(|image| Self(image.into()))
    }
}

/// A record in serde's data model: every name a string, an entity by its
/// identity's bits, an asset by its sixteen bytes.
#[derive(Serialize, Deserialize)]
#[serde(rename = "khora.RecordImage")]
enum Image {
    Unit,
    Bool(bool),
    I64(i64),
    U64(u64),
    F32(f32),
    F64(f64),
    Decimal(f64),
    Char(char),
    Str(String),
    Bytes(Vec<u8>),
    None,
    Some(Box<Image>),
    Seq(Vec<Image>),
    Map(Vec<(Image, Image)>),
    UnitStruct(String),
    Struct(String, Vec<(String, Image)>),
    TupleStruct(String, Vec<Image>),
    Newtype(String, Box<Image>),
    Variant(String, String, PayloadImage),
    /// An entity's identity bits, `None` for one outside the save.
    Entity(Option<u64>),
    Asset([u8; 16]),
}

impl From<&Record> for Image {
    fn from(record: &Record) -> Self {
        let items = |items: &[Record]| items.iter().map(Image::from).collect();
        let fields = |fields: &[(String, Record)]| {
            fields
                .iter()
                .map(|(name, value)| (name.clone(), Image::from(value)))
                .collect()
        };
        match record {
            Record::Unit => Self::Unit,
            Record::Bool(v) => Self::Bool(*v),
            Record::I64(v) => Self::I64(*v),
            Record::U64(v) => Self::U64(*v),
            Record::F32(v) => Self::F32(*v),
            Record::F64(v) => Self::F64(*v),
            Record::Decimal(v) => Self::Decimal(*v),
            Record::Char(v) => Self::Char(*v),
            Record::Str(v) => Self::Str(v.clone()),
            Record::Bytes(v) => Self::Bytes(v.clone()),
            Record::None => Self::None,
            Record::Some(inner) => Self::Some(Box::new(Self::from(&**inner))),
            Record::Seq(values) => Self::Seq(items(values)),
            Record::Map(entries) => Self::Map(
                entries
                    .iter()
                    .map(|(key, value)| (Self::from(key), Self::from(value)))
                    .collect(),
            ),
            Record::UnitStruct { name } => Self::UnitStruct(name.clone()),
            Record::Struct {
                name,
                fields: named,
            } => Self::Struct(name.clone(), fields(named)),
            Record::TupleStruct { name, fields } => Self::TupleStruct(name.clone(), items(fields)),
            Record::Newtype { name, value } => {
                Self::Newtype(name.clone(), Box::new(Self::from(&**value)))
            }
            Record::Variant {
                enum_name,
                variant,
                payload,
            } => Self::Variant(
                enum_name.clone(),
                variant.clone(),
                match payload {
                    VariantPayload::Unit => PayloadImage::Unit,
                    VariantPayload::Newtype(inner) => {
                        PayloadImage::Newtype(Box::new(Self::from(&**inner)))
                    }
                    VariantPayload::Tuple(values) => PayloadImage::Tuple(items(values)),
                    VariantPayload::Struct(named) => PayloadImage::Struct(fields(named)),
                },
            ),
            Record::Entity(EntityRef::Id(id)) => Self::Entity(Some(id.to_bits())),
            Record::Entity(EntityRef::Outside) => Self::Entity(None),
            Record::Asset(uuid) => Self::Asset(*uuid.as_bytes()),
        }
    }
}

impl From<Image> for Record {
    fn from(image: Image) -> Self {
        let items = |items: Vec<Image>| items.into_iter().map(Record::from).collect();
        let fields = |fields: Vec<(String, Image)>| {
            fields
                .into_iter()
                .map(|(name, value)| (name, Record::from(value)))
                .collect()
        };
        match image {
            Image::Unit => Self::Unit,
            Image::Bool(v) => Self::Bool(v),
            Image::I64(v) => Self::I64(v),
            Image::U64(v) => Self::U64(v),
            Image::F32(v) => Self::F32(v),
            Image::F64(v) => Self::F64(v),
            Image::Decimal(v) => Self::Decimal(v),
            Image::Char(v) => Self::Char(v),
            Image::Str(v) => Self::Str(v),
            Image::Bytes(v) => Self::Bytes(v),
            Image::None => Self::None,
            Image::Some(inner) => Self::Some(Box::new(Self::from(*inner))),
            Image::Seq(values) => Self::Seq(items(values)),
            Image::Map(entries) => Self::Map(
                entries
                    .into_iter()
                    .map(|(key, value)| (Self::from(key), Self::from(value)))
                    .collect(),
            ),
            Image::UnitStruct(name) => Self::UnitStruct { name },
            Image::Struct(name, named) => Self::Struct {
                name,
                fields: fields(named),
            },
            Image::TupleStruct(name, values) => Self::TupleStruct {
                name,
                fields: items(values),
            },
            Image::Newtype(name, value) => Self::Newtype {
                name,
                value: Box::new(Self::from(*value)),
            },
            Image::Variant(enum_name, variant, payload) => Self::Variant {
                enum_name,
                variant,
                payload: match payload {
                    PayloadImage::Unit => VariantPayload::Unit,
                    PayloadImage::Newtype(inner) => {
                        VariantPayload::Newtype(Box::new(Self::from(*inner)))
                    }
                    PayloadImage::Tuple(values) => VariantPayload::Tuple(items(values)),
                    PayloadImage::Struct(named) => VariantPayload::Struct(fields(named)),
                },
            },
            Image::Entity(Some(bits)) => Self::Entity(EntityRef::Id(PersistentId::from_bits(bits))),
            Image::Entity(None) => Self::Entity(EntityRef::Outside),
            Image::Asset(bytes) => Self::Asset(AssetUUID::from_bytes(bytes)),
        }
    }
}

/// What a variant carries, in the image.
#[derive(Serialize, Deserialize)]
#[serde(rename = "khora.PayloadImage")]
enum PayloadImage {
    Unit,
    Newtype(Box<Image>),
    Tuple(Vec<Image>),
    Struct(Vec<(String, Image)>),
}

/// The references of an image: it holds entities as plain data, never as a
/// running world's ids.
struct PlainData;

impl ReferenceWriter for PlainData {
    fn write_entity(&mut self, _: EntityId) -> EntityRef {
        EntityRef::Outside
    }
}

impl ReferenceReader for PlainData {
    fn read_entity(&mut self, reference: EntityRef) -> Result<EntityId, RecordError> {
        Err(RecordError(format!(
            "an image holds no entity of a world: {reference:?}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use khora_core::asset::AssetUUID;
    use khora_core::ecs::PersistentId;

    use super::{OwnRecord, PlainData};
    use crate::scene::record::{to_record, EntityRef, Record, VariantPayload};

    /// Every kind of record, nested: what an image must keep exactly.
    fn every_kind() -> Record {
        Record::Struct {
            name: "Holder".to_owned(),
            fields: vec![
                ("unit".to_owned(), Record::Unit),
                ("bool".to_owned(), Record::Bool(true)),
                ("i64".to_owned(), Record::I64(-3)),
                ("u64".to_owned(), Record::U64(u64::MAX)),
                ("f32".to_owned(), Record::F32(f32::NAN)),
                ("f64".to_owned(), Record::F64(f64::NEG_INFINITY)),
                ("decimal".to_owned(), Record::Decimal(0.1)),
                ("char".to_owned(), Record::Char('é')),
                ("str".to_owned(), Record::Str("text".to_owned())),
                ("bytes".to_owned(), Record::Bytes(vec![0, 255])),
                ("none".to_owned(), Record::None),
                ("some".to_owned(), Record::Some(Box::new(Record::U64(1)))),
                (
                    "map".to_owned(),
                    Record::Map(vec![(Record::Str("k".to_owned()), Record::I64(2))]),
                ),
                (
                    "unit_struct".to_owned(),
                    Record::UnitStruct {
                        name: "Marker".to_owned(),
                    },
                ),
                (
                    "tuple".to_owned(),
                    Record::TupleStruct {
                        name: "Pair".to_owned(),
                        fields: vec![Record::U64(1), Record::U64(2)],
                    },
                ),
                (
                    "newtype".to_owned(),
                    Record::Newtype {
                        name: "Meters".to_owned(),
                        value: Box::new(Record::F32(2.5)),
                    },
                ),
                (
                    "variants".to_owned(),
                    Record::Seq(
                        [
                            VariantPayload::Unit,
                            VariantPayload::Newtype(Box::new(Record::Bool(false))),
                            VariantPayload::Tuple(vec![Record::I64(1)]),
                            VariantPayload::Struct(vec![("x".to_owned(), Record::F64(1.0))]),
                        ]
                        .into_iter()
                        .map(|payload| Record::Variant {
                            enum_name: "Shape".to_owned(),
                            variant: "Form".to_owned(),
                            payload,
                        })
                        .collect(),
                    ),
                ),
                (
                    "entity".to_owned(),
                    Record::Entity(EntityRef::Id(PersistentId::from_bits(7))),
                ),
                ("outside".to_owned(), Record::Entity(EntityRef::Outside)),
                (
                    "asset".to_owned(),
                    Record::Asset(AssetUUID::new_v5("meshes/rock.gltf")),
                ),
            ],
        }
    }

    /// A record read back from the image a record writer wrote of it is the
    /// record, every name, float and reference kept.
    #[test]
    fn a_record_reads_back_from_its_image() {
        let record = every_kind();
        let image =
            to_record(&OwnRecord(record.clone()), &mut PlainData).expect("an image is written");
        let back = OwnRecord::from_image(&image).expect("an image reads back");
        // NaN is never equal to itself: compare the trees through their text.
        assert_eq!(format!("{back:?}"), format!("{record:?}"));
    }

    /// A record that is no image is refused, not read as some other record.
    #[test]
    fn a_record_that_is_no_image_is_refused() {
        assert!(OwnRecord::from_image(&Record::Str("not an image".to_owned())).is_err());
    }
}
