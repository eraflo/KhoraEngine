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

//! The functions a registration of a concrete material type is made of.

use std::sync::OnceLock;

use khora_core::asset::Material;
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::scene::record::{
    resolve, to_record, Record, RecordError, ReferenceReader, ReferenceWriter, ReportEntry,
};
use crate::scene::schema::TraceSummary;

/// Implements `to_record` for a concrete material type.
pub(super) fn concrete_to_record<M: Material + Serialize + 'static>(
    material: &dyn Material,
    references: &mut dyn ReferenceWriter,
) -> Option<Result<Record, RecordError>> {
    material
        .as_any()
        .downcast_ref::<M>()
        .map(|material| to_record(material, references))
}

/// Implements `to_positional` for a concrete material type.
pub(super) fn concrete_to_positional<M: Material + Serialize + 'static>(
    material: &dyn Material,
    out: &mut Vec<u8>,
    references: &mut dyn ReferenceWriter,
) -> Option<Result<(), RecordError>> {
    material
        .as_any()
        .downcast_ref::<M>()
        .map(|material| crate::scene::positional::to_positional(material, out, references))
}

/// Implements `from_positional` for a concrete material type.
pub(super) fn concrete_from_positional<M: Material + DeserializeOwned + 'static>(
    bytes: &[u8],
    references: &mut dyn ReferenceReader,
) -> Result<Box<dyn Material>, RecordError> {
    crate::scene::positional::from_positional::<M>(bytes, references)
        .map(|material| Box::new(material) as Box<dyn Material>)
}

/// Implements `traced` for a concrete material type: its schema, traced once into `cell`.
///
/// Each material holds a cell of its own: a static in a generic function
/// would be shared by every type.
pub(super) fn concrete_traced<M: DeserializeOwned>(
    cell: &'static OnceLock<TraceSummary>,
) -> &'static TraceSummary {
    cell.get_or_init(|| TraceSummary::of(&crate::scene::schema::schema_of::<M>()))
}

/// Implements `stage` for a concrete material type.
pub(super) fn concrete_stage<M: Material + Serialize + DeserializeOwned + 'static>(
    record: &Record,
    references: &mut dyn ReferenceReader,
) -> Result<(Box<dyn Material>, Vec<ReportEntry>), RecordError> {
    let (material, report) = resolve::<M>(record, references)?;
    Ok((Box::new(material) as Box<dyn Material>, report))
}
