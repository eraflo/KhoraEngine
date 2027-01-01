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

//! Asset types and the caches that hold their loaded handles.

mod arrivals;
mod asset_value_registration;
mod audio;
mod changes;
mod cpu_reader_registration;
pub mod eviction;
mod followed;
mod inline_material;
mod journal;
mod local_source_registration;
mod named;
mod named_index;
mod pins;
mod procedural_mesh;
mod references;
mod rereadable;
mod restores;
mod saved_local_source;
mod storage;
mod store;

pub use arrivals::*;
pub use asset_value_registration::{AssetValueRegistration, InsertFn, RestoreFn};
pub use audio::*;
pub use changes::AssetChanges;
pub use cpu_reader_registration::CpuReaderRegistration;
pub use eviction::{AssetEviction, LivenessConfig};
pub use followed::Followed;
pub use local_source_registration::{
    check_local_source_shapes, check_local_sources, LocalSourceRegistration, PublishLocalFn,
    ReadLocalFn,
};
pub(crate) use local_source_registration::{local_source_from_bytes, local_source_to_bytes};
pub use named::NamedSet;
pub use named_index::{NamedIndex, SharedNamedIndex};
pub use pins::AssetPins;
pub(crate) use references::{
    declared_names_assets, declared_page_references, references_keeping_sources, LocalPayload,
};
pub use references::{
    declared_references, declared_references_changed, AssetReferenceRegistration, AssetReferences,
    ReferenceScan,
};
pub use rereadable::Rereadable;
pub use restores::Restores;
pub use saved_local_source::SavedLocalSource;
pub use storage::*;
pub use store::AssetStore;
