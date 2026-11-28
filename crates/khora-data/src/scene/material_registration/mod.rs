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

//! The registrations, made through `inventory`, by which any material type, a
//! plugin's included, is saved and read back by its type name.

mod built_in;
mod concrete;
mod saved_forms;
mod traces;

use inventory::collect;
use khora_core::asset::Material;

use super::record::{Record, RecordError, ReferenceReader, ReferenceWriter, ReportEntry};
pub use saved_forms::{
    material_from_json, material_from_record, material_to_json, material_to_record,
};
pub(crate) use saved_forms::{material_from_positional, material_to_positional};
pub use traces::check_material_shapes;
pub(crate) use traces::{materials_schema, materials_stopped_at, materials_unsupported_shape};

/// Writes a `dyn Material` as a record, its references through the writer.
pub type MaterialToRecordFn =
    fn(&dyn Material, &mut dyn ReferenceWriter) -> Option<Result<Record, RecordError>>;

/// Writes a `dyn Material` by position, its references through the writer.
pub type MaterialToPositionalFn =
    fn(&dyn Material, &mut Vec<u8>, &mut dyn ReferenceWriter) -> Option<Result<(), RecordError>>;

/// Reads a material back from its positional bytes.
pub type MaterialFromPositionalFn =
    fn(&[u8], &mut dyn ReferenceReader) -> Result<Box<dyn Material>, RecordError>;

/// Reads a material back from a record, and says what the read adapted.
pub type MaterialStageFn = fn(
    &Record,
    &mut dyn ReferenceReader,
) -> Result<(Box<dyn Material>, Vec<ReportEntry>), RecordError>;

/// Registration entry for a serializable material type.
///
/// Each material type submits one via `inventory::submit!`.
pub struct MaterialRegistration {
    /// Unique type name: what a save and a `.kmat` file name the material by.
    pub type_name: &'static str,
    /// Writes a `dyn Material` as a record. `None` if the material is not
    /// this registration's concrete type.
    pub to_record: MaterialToRecordFn,
    /// Reads a material back from a record.
    pub stage: MaterialStageFn,
    /// Writes a `dyn Material` by position, as a snapshot holds it. `None`
    /// if the material is not this registration's concrete type.
    pub to_positional: MaterialToPositionalFn,
    /// Reads a material back from its positional bytes, consumed exactly.
    pub from_positional: MaterialFromPositionalFn,
    /// The fingerprint of the concrete type's schema.
    pub schema: fn() -> u64,
    /// Whether that schema was traced in full.
    pub schema_complete: fn() -> bool,
    /// The first shape the concrete type saves that only a self-describing input reads.
    ///
    /// Described for a person; the boot refuses such a material ([`check_material_shapes`]).
    pub unsupported_shape: fn() -> Option<String>,
    /// The first field of the concrete type whose value refused every value
    /// the trace answered, described for a person: where its trace stopped.
    pub schema_stopped_at: fn() -> Option<String>,
    /// Creates a default instance of this material type (for placeholder handles).
    pub create_default: fn() -> Box<dyn Material>,
    /// Writes a `dyn Material` as editable JSON, `None` if it is not this registration's type.
    pub serialize_json: fn(&dyn Material) -> Option<serde_json::Value>,
    /// Deserializes a serde-JSON value (as produced by `serialize_json`) back
    /// into a `Box<dyn Material>`.
    pub deserialize_json: fn(&serde_json::Value) -> Result<Box<dyn Material>, String>,
}

collect!(MaterialRegistration);
