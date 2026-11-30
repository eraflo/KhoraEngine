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

//! The `DecoderRegistration` inventory entry: an asset decoder registered on
//! the `AssetService` at startup.

use khora_core::asset::{AssetKind, AssetUUID};

use super::AssetService;

/// Returns the direct dependencies the file at `path` names in its `bytes`, possibly repeated.
///
/// `path` is the file's forward-slash key under `assets/`; `uuid_of` gives the
/// UUID of a path the bytes name, the one its target is indexed under.
pub type DependenciesOf =
    fn(path: &str, bytes: &[u8], uuid_of: &dyn Fn(&str) -> AssetUUID) -> Vec<AssetUUID>;

/// Inventory entry for an `AssetDecoder` registered on every [`AssetService`] at startup.
///
/// For a kind with one canonical decoder (`texture`, `font`). A kind whose
/// backends compete (`sound`, `mesh`) is registered at the call site instead;
/// `decoders/audio/mod.rs` and `decoders/mesh/mod.rs` say why.
///
/// ```ignore
/// inventory::submit! {
///     DecoderRegistration {
///         kind: kinds::TEXTURE,
///         register: |svc| {
///             svc.register_decoder::<CpuTexture>(kinds::TEXTURE.name(), TextureDecoder);
///         },
///         dependencies_of: None,
///     }
/// }
/// ```
pub struct DecoderRegistration {
    /// The asset kind the decoder handles, that of its files' extensions
    /// ([`kind_for_extension`](crate::asset::kind_for_extension)).
    pub kind: AssetKind,
    /// Registers the decoder on an [`AssetService`].
    ///
    /// A plain function pointer, so the entry is `'static` for `inventory::submit!`.
    pub register: fn(&mut AssetService),
    /// Reads the assets a file of the kind depends on, for the asset index.
    ///
    /// `None` for a kind whose files name no other asset; the index then never
    /// reads them.
    pub dependencies_of: Option<DependenciesOf>,
}

inventory::collect!(DecoderRegistration);
