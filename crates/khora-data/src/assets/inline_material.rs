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

//! The saved forms of an [`InlineMaterial`]: its material's type name and fields.

use std::sync::OnceLock;

use khora_core::asset::{InlineMaterial, Material};

use super::{LocalSourceRegistration, SavedLocalSource};
use crate::scene::record::{
    Record, RecordError, RecordName, ReferenceReader, ReferenceWriter, ReportEntry, VariantPayload,
};
use crate::scene::schema::TraceSummary;
use crate::scene::{
    material_from_json, material_from_record, material_to_json, material_to_record,
    materials_stopped_at, materials_traced_in_full, materials_unsupported_shape,
};

/// The field naming the material's registered type.
const TYPE_NAME: &str = "type_name";

/// The field holding the material itself.
const MATERIAL: &str = "material";

inventory::submit!(LocalSourceRegistration::of::<
    Box<dyn Material>,
    InlineMaterial,
>());

impl SavedLocalSource<Box<dyn Material>> for InlineMaterial {
    // The type is named beside the fields: a self-describing format keeps
    // field names, not struct names, and the type picks the registration
    // that reads it back.
    fn to_payload(
        &self,
        references: &mut dyn ReferenceWriter,
    ) -> Result<VariantPayload, RecordError> {
        let (type_name, material) = material_to_record(self.material(), references)?;
        Ok(VariantPayload::Struct(vec![
            (
                RecordName::fixed(TYPE_NAME),
                Record::Str(type_name.to_owned()),
            ),
            (RecordName::fixed(MATERIAL), material),
        ]))
    }

    fn from_payload(
        payload: &Record,
        references: &mut dyn ReferenceReader,
    ) -> Result<(Self, Vec<ReportEntry>), RecordError> {
        let Some(Record::Str(type_name)) = field(payload, TYPE_NAME) else {
            return Err(RecordError(
                "an inline material without its type name".to_owned(),
            ));
        };
        let material = field(payload, MATERIAL)
            .ok_or_else(|| RecordError("an inline material without its value".to_owned()))?;
        let (material, mut report) = material_from_record(type_name, material, references)?;
        for entry in &mut report {
            entry.path = if entry.path.is_empty() {
                MATERIAL.to_owned()
            } else {
                format!("{MATERIAL}.{}", entry.path)
            };
        }
        Ok((InlineMaterial::new(material), report))
    }

    /// Says it of every registered material, since an inline one may be any of
    /// them; traced once, the materials being fixed when the program is linked.
    fn traced() -> &'static TraceSummary {
        static TRACED: OnceLock<TraceSummary> = OnceLock::new();
        TRACED.get_or_init(|| TraceSummary {
            complete: materials_traced_in_full(),
            unsupported: materials_unsupported_shape(),
            stopped_at: materials_stopped_at(),
        })
    }

    fn to_json(&self) -> Option<serde_json::Value> {
        material_to_json(self.material())
    }

    fn from_json(value: &serde_json::Value) -> Result<Self, String> {
        material_from_json(value).map(InlineMaterial::new)
    }
}

/// Returns the field `name` of a payload, as written or as a self-describing format reads it.
fn field<'a>(payload: &'a Record, name: &str) -> Option<&'a Record> {
    match payload {
        Record::Struct { fields, .. } => fields
            .iter()
            .find_map(|(key, value)| (key == name).then_some(value)),
        Record::Map(entries) => entries.iter().find_map(|(key, value)| match key {
            Record::Str(key) if key == name => Some(value),
            _ => None,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An inline material's summary covers every registered material.
    #[test]
    fn an_inline_material_summary_covers_every_registered_material() {
        let summary = <InlineMaterial as SavedLocalSource<Box<dyn Material>>>::traced();

        assert_eq!(summary.complete, materials_traced_in_full());
        assert_eq!(summary.unsupported, materials_unsupported_shape());
        assert_eq!(summary.stopped_at, materials_stopped_at());
    }
}
