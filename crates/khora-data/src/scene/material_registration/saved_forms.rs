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

//! A material's saved forms — a record, positional bytes, editable JSON —
//! written and read by the registration of its type name.

use khora_core::asset::{Material, StandardMaterial};

use super::MaterialRegistration;
use crate::scene::record::{
    to_record, Record, RecordError, ReferenceReader, ReferenceWriter, ReportEntry,
};

/// Writes a material down: its type name and its record.
///
/// No registration claiming the material is not a reason to lose it: it is
/// written as a standard material of the same base color, the one thing every
/// material has.
///
/// # Errors
///
/// When the material, or its fallback, cannot be written as a record.
pub fn material_to_record(
    material: &dyn Material,
    references: &mut dyn ReferenceWriter,
) -> Result<(&'static str, Record), RecordError> {
    for reg in inventory::iter::<MaterialRegistration> {
        if let Some(record) = (reg.to_record)(material, references) {
            return Ok((reg.type_name, record?));
        }
    }
    log::warn!(
        "no MaterialRegistration claims a material; saving its base color as a StandardMaterial"
    );
    let fallback = StandardMaterial {
        base_color: material.base_color(),
        ..Default::default()
    };
    Ok(("StandardMaterial", to_record(&fallback, references)?))
}

/// Reads a material back from its type name and record.
///
/// # Errors
///
/// When no registered material type is named `type_name`, or the record does not
/// read as that type.
pub fn material_from_record(
    type_name: &str,
    record: &Record,
    references: &mut dyn ReferenceReader,
) -> Result<(Box<dyn Material>, Vec<ReportEntry>), RecordError> {
    inventory::iter::<MaterialRegistration>
        .into_iter()
        .find(|reg| reg.type_name == type_name)
        .ok_or_else(|| RecordError(format!("no material type `{type_name}`")))
        .and_then(|reg| (reg.stage)(record, references))
}

/// Returns a material as editable JSON: `{ "type_name": <name>, "material": <material> }`.
///
/// `None` if no registration claims the material.
pub fn material_to_json(material: &dyn Material) -> Option<serde_json::Value> {
    for reg in inventory::iter::<MaterialRegistration> {
        if let Some(material_json) = (reg.serialize_json)(material) {
            return Some(serde_json::json!({
                "type_name": reg.type_name,
                "material": material_json,
            }));
        }
    }
    None
}

/// Returns the material [`material_to_json`] wrote.
///
/// # Errors
///
/// When the JSON lacks a part, names no registered type, or does not decode.
pub fn material_from_json(value: &serde_json::Value) -> Result<Box<dyn Material>, String> {
    let type_name = value
        .get("type_name")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "material JSON missing string 'type_name'".to_string())?;
    let material_value = value
        .get("material")
        .ok_or_else(|| "material JSON missing 'material' object".to_string())?;
    inventory::iter::<MaterialRegistration>
        .into_iter()
        .find(|reg| reg.type_name == type_name)
        .ok_or_else(|| format!("No MaterialRegistration found for type '{type_name}'"))
        .and_then(|reg| (reg.deserialize_json)(material_value))
}

/// Writes a material by position: its type name, then its bytes — what
/// its own registration wrote.
///
/// No registration claiming the material falls back as the record does: a
/// standard material of the same base color.
///
/// # Errors
///
/// When the material, or its fallback, cannot be written by position.
pub(crate) fn material_to_positional(
    material: &dyn Material,
    references: &mut dyn ReferenceWriter,
) -> Result<(&'static str, Vec<u8>), RecordError> {
    let mut bytes = Vec::new();
    for reg in inventory::iter::<MaterialRegistration> {
        if let Some(written) = (reg.to_positional)(material, &mut bytes, references) {
            return written.map(|()| (reg.type_name, bytes));
        }
    }
    let fallback = StandardMaterial {
        base_color: material.base_color(),
        ..StandardMaterial::default()
    };
    crate::scene::positional::to_positional(&fallback, &mut bytes, references)?;
    Ok(("StandardMaterial", bytes))
}

/// Returns the material `type_name` names, read from its positional bytes.
///
/// # Errors
///
/// When no registered material type is named `type_name`, or the bytes do not
/// read as that type, consumed exactly.
pub(crate) fn material_from_positional(
    type_name: &str,
    bytes: &[u8],
    references: &mut dyn ReferenceReader,
) -> Result<Box<dyn Material>, RecordError> {
    let reg = inventory::iter::<MaterialRegistration>
        .into_iter()
        .find(|reg| reg.type_name == type_name)
        .ok_or_else(|| RecordError(format!("no material type `{type_name}`")))?;
    (reg.from_positional)(bytes, references)
}
