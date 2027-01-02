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

//! Material decoder: `.kmat` RON bytes → `Box<dyn Material>`.
//!
//! See the book: reference/formats.md, "`.kmat` — material file".

use std::error::Error;

use khora_core::asset::Material;
use khora_data::scene::MaterialRegistration;

use crate::asset::{AssetDecoder, DecoderRegistration};

mod dependencies;

use dependencies::material_dependencies;

/// Decodes a `.kmat` RON document into the [`Material`] its `type_name` registers.
///
/// A missing `type_name`, an unknown type or a field that does not decode fails
/// the load: there is no fallback material.
#[derive(Clone, Default)]
pub struct MaterialDecoder;

impl AssetDecoder<Box<dyn Material>> for MaterialDecoder {
    fn sniff(&self, head: &[u8]) -> bool {
        crate::trust::looks_like_text(head)
    }

    fn limits(&self, trust: crate::trust::Trust) -> crate::trust::Limits {
        crate::trust::Limits::of(crate::trust::FileKind::Text, trust)
    }

    fn load(
        &self,
        bytes: &[u8],
    ) -> Result<Box<dyn Material>, Box<dyn Error + Send + Sync + 'static>> {
        decode_material_inner(bytes)
    }
}

/// Decodes `.kmat` RON bytes into a [`Material`] without an [`AssetService`].
///
/// For the index builder, which reads a material's texture references while it
/// scans a project. Returns `None` on any failure; [`MaterialDecoder::load`]
/// says why.
///
/// [`AssetService`]: crate::asset::AssetService
pub fn decode_material(bytes: &[u8]) -> Option<Box<dyn Material>> {
    decode_material_inner(bytes).ok()
}

fn decode_material_inner(
    bytes: &[u8],
) -> Result<Box<dyn Material>, Box<dyn Error + Send + Sync + 'static>> {
    // RON is self-describing, so it parses into a JSON value tree: the
    // registrations' `deserialize_json` reads it, with no RON path of its own.
    let doc: serde_json::Value =
        ron::de::from_bytes(bytes).map_err(|e| format!("failed to parse .kmat RON: {e}"))?;

    let type_name = doc
        .get("type_name")
        .and_then(serde_json::Value::as_str)
        .ok_or("`.kmat` missing string field `type_name`")?;

    let material_value = doc
        .get("material")
        .ok_or("`.kmat` missing field `material`")?;

    for reg in inventory::iter::<MaterialRegistration> {
        if reg.type_name == type_name {
            let material = (reg.deserialize_json)(material_value)
                .map_err(|e| format!("failed to decode `{type_name}` material: {e}"))?;
            return Ok(material);
        }
    }

    Err(format!("no MaterialRegistration found for type `{type_name}`").into())
}

inventory::submit! {
    DecoderRegistration {
        kind: khora_core::asset::kinds::MATERIAL,
        register: |svc| {
            svc.register_decoder::<Box<dyn Material>>(khora_core::asset::kinds::MATERIAL.name(), MaterialDecoder);
        },
        dependencies_of: Some(material_dependencies),
    }
}

#[cfg(test)]
mod tests;
