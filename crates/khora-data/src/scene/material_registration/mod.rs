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
pub use traces::check_material_shapes;
pub(crate) use traces::{
    materials_stopped_at, materials_traced_in_full, materials_unsupported_shape,
};

/// Writes a `dyn Material` as a record, its references through the writer.
pub type MaterialToRecordFn =
    fn(&dyn Material, &mut dyn ReferenceWriter) -> Option<Result<Record, RecordError>>;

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
    /// Returns what the trace of the concrete type says, traced once.
    ///
    /// The boot refuses a material whose saved form does not trace in full
    /// ([`check_material_shapes`]).
    pub traced: fn() -> &'static crate::scene::schema::TraceSummary,
    /// Creates a default instance of this material type (for placeholder handles).
    pub create_default: fn() -> Box<dyn Material>,
    /// Writes a `dyn Material` as editable JSON, `None` if it is not this registration's type.
    pub serialize_json: fn(&dyn Material) -> Option<serde_json::Value>,
    /// Deserializes a serde-JSON value (as produced by `serialize_json`) back
    /// into a `Box<dyn Material>`.
    pub deserialize_json: fn(&serde_json::Value) -> Result<Box<dyn Material>, String>,
}

collect!(MaterialRegistration);
