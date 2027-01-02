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

//! Asset I/O and decoding services.

mod asset_service;
mod asset_writer;
mod decoding;
mod defaults;
mod extensions;
mod file;
mod id_registry;
mod indexing;
mod io;
mod packs;
mod reader;
pub mod root_path;
mod watching;

pub use asset_service::*;
pub use decoders::*;
pub use decoding::decoder::*;
pub use decoding::decoder_registry::*;
pub use decoding::decoders;
pub use decoding::off_frame::{attach_decoding, install_decoding, DecodeHub};
pub use decoding::request_state::RequestState;
pub use decoding::requested::Requested;
pub use dependencies::*;
pub use extensions::{
    extension_for_kind, kind_for_extension, kind_of_path, refuse_kinds_named_like_extensions,
};
pub use file::*;
pub use id_registry::*;
pub(crate) use indexing::dependencies;
pub use indexing::external_file_lister_registration::{
    external_files_of, ExternalFileListerRegistration,
};
pub use indexing::external_file_record::ExternalFileRecord;
pub use indexing::index::{AssetIndex, MAX_INDEX_BYTES};
pub use indexing::index_builder::*;
pub use indexing::index_hub::{install_indexing, IndexHub, IndexOutcome};
pub use indexing::left_out_file::LeftOutFile;
pub use indexing::left_out_reason::LeftOutReason;
pub use io::*;
pub use packs::container::*;
pub use packs::manifest::*;
pub use packs::manifest_entry::ManifestEntry;
pub use packs::pack::*;
pub use packs::pack_builder::*;
pub use packs::pack_header::*;
pub use packs::pack_key;
pub use packs::packed_file::PackedFile;
pub use packs::signing;
pub use reader::*;
pub use watching::asset_change_event::{AssetChangeEvent, AssetChangeKind};
pub use watching::change::*;
pub use watching::event_budget::EventBudget;
pub use watching::watch::*;
pub use watching::watcher::*;

#[cfg(test)]
pub(crate) mod tests;
