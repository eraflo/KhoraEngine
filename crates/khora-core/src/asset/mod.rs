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

//! Provides the foundational traits and primitive types for Khora's asset system.
//!
//! This module defines the "common language" for all asset-related operations in the
//! engine. It contains the core contracts that other crates will implement or use,
//! but it has no knowledge of how assets are loaded or stored.
//!
//! The key components are:
//! - The [`Stored`] trait: a marker for every type the asset system can store and hand out.
//! - The [`Asset`] trait: the kind of value an asset reference names.
//! - Stable, unique identifiers used to reference assets throughout the engine.
//! - Abstract interfaces for loading and managing assets.
//!
//! These low-level primitives are the foundation upon which higher-level systems,
//! such as an asset database or a virtual file system (VFS), are built in other
//! crates.

mod asset_kind;
mod asset_kind_registration;
mod asset_uuid;
mod compression_kind;
mod content_hasher;
/// Font asset definitions and metadata.
pub mod font;
mod handle;
/// The asset kinds the engine declares, one constant each.
pub mod kinds;
mod materials;
mod metadata;
mod named_asset;
mod procedural_meshes;
mod requests;
/// Ergon script modules, as the asset system holds them.
pub mod script;
mod sources;
mod stored;

pub use asset_kind::AssetKind;
pub use asset_kind_registration::AssetKindRegistration;
pub use asset_uuid::*;
pub use compression_kind::CompressionKind;
pub use content_hasher::ContentHasher;
pub use handle::AssetHandle as Handle;
pub use handle::*;
pub use materials::*;
pub use metadata::*;
pub use named_asset::NamedAsset;
pub use procedural_meshes::procedural_mesh::ProceduralMesh;
pub use procedural_meshes::procedural_mesh_kind::ProceduralMeshKind;
pub use procedural_meshes::procedural_mesh_problem::ProceduralMeshProblem;
pub use requests::asset_decoding::AssetDecoding;
pub use requests::asset_indexing::AssetIndexing;
pub use requests::decode_request::DecodeRequest;
pub use requests::decoded::Decoded;
pub use requests::index_request::{IndexKind, IndexRequest, IndexTicket};
pub use requests::indexed_assets::IndexedAssets;
pub use script::ScriptModule;
pub use sources::asset_source::AssetSource;
pub use sources::local_source::LocalSource;
pub use sources::no_local_source::NoLocalSource;
pub use sources::reference_form::ReferenceForm;
pub use stored::Stored;

/// A value an asset reference can name: its kind, the value a reference can
/// carry itself, and the assets it cannot be made without.
pub trait Asset: Stored + Sized {
    /// The kind this value is indexed, referenced and scripted as.
    const KIND: AssetKind;

    /// The value a reference carries itself, [`NoLocalSource`] for a kind no
    /// reference can carry.
    type LocalSource: LocalSource<Self>;

    /// Appends to `out` every asset this value cannot be made without.
    fn dependencies(&self, out: &mut Vec<NamedAsset>);
}
