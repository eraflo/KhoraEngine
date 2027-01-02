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

//! What a save holds, by name: a [`Record`] is a value in serde's data model,
//! with entities and assets kept as references, not as a running world's ids.
//!
//! See the book: concepts/serialization.md, "Why records".

mod shared_record;
pub use shared_record::SharedRecord;
mod access;
mod blind;
mod de;
mod digest;
mod elements;
mod number;
mod one_variant;
mod own_form;
mod own_record;
mod recall;
mod record_name;
mod reference_form;
mod report;
mod report_kind;
mod report_path;
mod same;
mod self_describing;
mod ser;
mod tree;
mod value;
mod watch;

pub use de::{from_record, ReferenceReader};
pub use digest::Digest;
pub(in crate::scene) use number::Number;
pub(crate) use own_record::{OwnRecord, OWN_RECORD_NAME};
pub use record_name::RecordName;
pub(crate) use reference_form::{under_variant, uuid_in, variant_of};
pub use reference_form::{ASSET_VARIANT, MADE_VARIANT};
pub use report::{resolve, unusable_entries, LoadReport, ReportEntry};
pub use report_kind::ReportKind;
pub(crate) use same::same;
pub use ser::{to_record, ReferenceWriter};
pub use value::{EntityRef, Record, VariantPayload};

/// The serde name that marks an entity reference.
pub(crate) const ENTITY_NAME: &str = "khora.EntityId";

/// The serde name that marks an asset reference.
pub(crate) const ASSET_NAME: &str = "khora.AssetUUID";

/// The serde name of an asset a script value holds: its uuid, kind and form.
pub(crate) const SCRIPT_ASSET_NAME: &str = "khora.ScriptAsset";

/// The serde name of a value only this session holds, such as a reference to
/// a value made in code.
///
/// A record writer meeting it tells its references
/// ([`ReferenceWriter::write_session_only`]) and writes what it wraps.
pub(crate) const SESSION_ONLY_NAME: &str = "khora.SessionOnly";

/// How deep a value may nest.
///
/// A record comes from a file, which can claim any depth: this sits far above
/// any persisted value and far below what exhausts a thread's stack.
pub(crate) const MAX_DEPTH: usize = 128;

/// How an error says that an enum does not have a variant, before the variant's name.
const NO_VARIANT: &str = "unknown variant `";

/// Why a value could not be written to, or read from, a record.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordError(pub String);

impl RecordError {
    /// Returns whether the value was refused for being of `variant`, which its enum does not have.
    pub(crate) fn is_no_variant(&self, variant: &str) -> bool {
        self.0.contains(&format!("{NO_VARIANT}{variant}`"))
    }

    /// Returns whether the value was refused for a variant its enum does not have.
    pub(crate) fn is_of_no_variant(&self) -> bool {
        self.0.contains(NO_VARIANT)
    }
}

impl std::fmt::Display for RecordError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for RecordError {}

impl serde::ser::Error for RecordError {
    fn custom<T: std::fmt::Display>(message: T) -> Self {
        Self(message.to_string())
    }
}

impl serde::de::Error for RecordError {
    fn custom<T: std::fmt::Display>(message: T) -> Self {
        Self(message.to_string())
    }

    fn unknown_variant(variant: &str, expected: &'static [&'static str]) -> Self {
        let expected = expected.join("`, `");
        Self(format!("{NO_VARIANT}{variant}`, only `{expected}`"))
    }
}

#[cfg(test)]
mod tests;
