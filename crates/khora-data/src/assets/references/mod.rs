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

//! What names an asset: the references a value holds, listed through its
//! saved form, and the registrations through which every holder is found.

mod asset_references;
mod declared;
mod local_payload;
mod reference_collector;
mod reference_scan;
mod registration;

pub(crate) use asset_references::references_keeping_sources;
pub use asset_references::AssetReferences;
pub(crate) use declared::{declared_names_assets, declared_page_references};
pub use declared::{declared_references, declared_references_changed};
pub(crate) use local_payload::LocalPayload;
pub use reference_scan::ReferenceScan;
pub use registration::AssetReferenceRegistration;

#[cfg(test)]
mod tests;
