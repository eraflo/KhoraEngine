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

//! The forms an asset reference is recorded in, and the one a record reader
//! hands the reference it reads.
//!
//! A reference is a variant: `Asset` or `Made` carrying a uuid, or its local
//! source's variant carrying the source's record. A record reader reads that
//! source itself, through the [`LocalSourceRegistration`] its kind and variant
//! name, and hands the reference its compact form: the same variant,
//! carrying the uuid or the source's bytes. A local source no
//! registration names is handed over undecoded, as a newtype named
//! [`LOCAL_RECORD_NAME`] wrapping its record, for the reference to read with
//! its own codec.

use crate::scene::record::RecordName;
use khora_core::asset::{AssetKind, AssetUUID};

use crate::assets::LocalSourceRegistration;

use super::{Record, RecordError, ReferenceReader, ReportEntry, VariantPayload};

/// The variant of a reference to a project asset, in a record and in the
/// inspector's JSON form.
pub const ASSET_VARIANT: &str = "Asset";

/// The variant of a reference to a value made in code, in a record and in the
/// inspector's JSON form.
pub const MADE_VARIANT: &str = "Made";

/// The serde name of a local source a record reader hands a reference undecoded.
pub(crate) const LOCAL_RECORD_NAME: &str = "khora.LocalSourceRecord";

/// Returns the variant a recorded reference names and what it carries, as
/// written or as a self-describing format reads it (a map keyed by the variant).
///
/// # Errors
/// When `record` is no variant, nor a map of one entry keyed by a name.
pub(crate) fn variant_of(record: &Record) -> Result<(&str, Record), RecordError> {
    match record {
        Record::Variant {
            variant, payload, ..
        } => Ok((variant, carried(payload))),
        Record::Map(entries) if entries.len() == 1 => match &entries[0] {
            (Record::Str(variant), value) => Ok((variant, value.clone())),
            _ => Err(RecordError(
                "an asset reference keyed by a non-name".to_owned(),
            )),
        },
        _ => Err(RecordError(
            "an asset reference is recorded as one of its forms".to_owned(),
        )),
    }
}

/// Returns the uuid a form carries.
///
/// # Errors
/// When `carried` is no asset uuid.
pub(crate) fn uuid_in(carried: &Record) -> Result<AssetUUID, RecordError> {
    match carried {
        Record::Asset(uuid) => Ok(*uuid),
        _ => Err(RecordError(
            "an asset reference without its uuid".to_owned(),
        )),
    }
}

/// Returns `report` with each path placed under the variant `local`.
pub(crate) fn under_variant(local: &str, mut report: Vec<ReportEntry>) -> Vec<ReportEntry> {
    for entry in &mut report {
        entry.path = if entry.path.is_empty() {
            local.to_owned()
        } else {
            format!("{local}.{}", entry.path)
        };
    }
    report
}

/// Returns the compact form of the recorded reference `record` to an asset
/// of the kind named `kind`, and what reading its local source adapted.
///
/// Each adaptation is at its path within the reference. A reference to a
/// value made in code tells `references` it holds what only a session holds.
///
/// A local form no registration of that kind and variant names is handed on
/// undecoded: the reference reading it reads it with its own codec, or
/// refuses a variant that is none of its forms.
///
/// # Errors
/// When `record` names no form, carries no uuid where one is due, or a
/// registered local source does not read.
pub(super) fn compact_form(
    record: &Record,
    kind: &str,
    references: &mut dyn ReferenceReader,
) -> Result<(Record, Vec<ReportEntry>), RecordError> {
    let (variant, carried) = variant_of(record)?;
    let (held, report) = match variant {
        ASSET_VARIANT => (Record::Asset(uuid_in(&carried)?), Vec::new()),
        MADE_VARIANT => {
            references.read_session_only();
            (Record::Asset(uuid_in(&carried)?), Vec::new())
        }
        local => match AssetKind::named(kind)
            .and_then(|kind| LocalSourceRegistration::named(kind, local))
        {
            Some(registration) => {
                let (bytes, report) = (registration.read)(&carried, references)?;
                (Record::Bytes(bytes), under_variant(local, report))
            }
            None => (
                Record::Newtype {
                    name: RecordName::fixed(LOCAL_RECORD_NAME),
                    value: Box::new(carried),
                },
                Vec::new(),
            ),
        },
    };
    let form = Record::Variant {
        enum_name: String::new().into(),
        variant: variant.into(),
        payload: VariantPayload::Newtype(Box::new(held)),
    };
    Ok((form, report))
}

/// Returns what a variant carries as a plain record.
fn carried(payload: &VariantPayload) -> Record {
    match payload {
        VariantPayload::Newtype(inner) => (**inner).clone(),
        VariantPayload::Struct(fields) => Record::Struct {
            name: String::new().into(),
            fields: fields.clone(),
        },
        VariantPayload::Tuple(items) => Record::Seq(items.clone()),
        VariantPayload::Unit => Record::Unit,
    }
}

#[cfg(test)]
mod tests {
    use khora_core::ecs::entity::EntityId;

    use super::*;
    use crate::scene::record::EntityRef;

    /// The name of the mesh kind, which a mesh reference's compact form is named for.
    const MESH: &str = khora_core::asset::kinds::MESH.name();

    /// Reads no entity, and counts what only a session holds.
    #[derive(Default)]
    struct Heard(usize);

    impl ReferenceReader for Heard {
        fn read_entity(&mut self, _: EntityRef) -> Result<EntityId, RecordError> {
            Err(RecordError("no entity here".to_owned()))
        }

        fn read_session_only(&mut self) {
            self.0 += 1;
        }
    }

    /// `variant` carrying `held`, as a record writer writes it.
    fn written(variant: &str, held: Record) -> Record {
        Record::Variant {
            enum_name: RecordName::fixed("AssetRef<Mesh>"),
            variant: variant.into(),
            payload: VariantPayload::Newtype(Box::new(held)),
        }
    }

    /// A uuid form is handed on as it is; a made one is heard as session-only.
    #[test]
    fn a_uuid_form_is_handed_on_and_a_made_one_heard() {
        let uuid = AssetUUID::new_v5("meshes/rock.gltf");
        let mut heard = Heard::default();

        let (asset, report) = compact_form(
            &written(ASSET_VARIANT, Record::Asset(uuid)),
            MESH,
            &mut heard,
        )
        .expect("an asset form reads");
        assert!(report.is_empty());
        assert_eq!(variant_of(&asset).expect("a form").0, ASSET_VARIANT);
        assert_eq!(heard.0, 0);

        let keyed = Record::Map(vec![(
            Record::Str(MADE_VARIANT.to_owned()),
            Record::Asset(uuid),
        )]);
        let (made, _) = compact_form(&keyed, MESH, &mut heard).expect("a made form reads");
        assert_eq!(
            variant_of(&made).expect("a form"),
            (MADE_VARIANT, Record::Asset(uuid))
        );
        assert_eq!(heard.0, 1, "a made value is heard once");
    }

    /// A local form is read by its registration into its bytes.
    ///
    /// A variant no registration reads is handed on undecoded, its record
    /// wrapped, for the reference to read or refuse.
    #[test]
    fn a_local_form_is_read_by_its_registration() {
        let procedural = Record::Variant {
            enum_name: RecordName::fixed("AssetRef<Mesh>"),
            variant: RecordName::fixed("Procedural"),
            payload: VariantPayload::Struct(vec![
                (RecordName::fixed("kind"), Record::Str("Cube".to_owned())),
                (
                    RecordName::fixed("params"),
                    Record::Seq(vec![Record::F32(1.0); 4]),
                ),
            ]),
        };
        let (form, _) = compact_form(&procedural, MESH, &mut Heard::default())
            .unwrap_or_else(|e| panic!("a procedural form reads: {e}"));
        assert!(matches!(
            variant_of(&form).expect("a form"),
            ("Procedural", Record::Bytes(bytes)) if !bytes.is_empty()
        ));

        let unknown = written("Sculpted", Record::Unit);
        let (handed, _) = compact_form(&unknown, MESH, &mut Heard::default())
            .unwrap_or_else(|e| panic!("an unregistered form is handed on: {e}"));
        assert!(matches!(
            variant_of(&handed).expect("a form"),
            ("Sculpted", Record::Newtype { name, value }) if name == LOCAL_RECORD_NAME && *value == Record::Unit
        ));
        assert!(compact_form(
            &written(ASSET_VARIANT, Record::Unit),
            MESH,
            &mut Heard::default()
        )
        .is_err());
    }
}
