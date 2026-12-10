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

//! [`AssetChanges`]: what changed in an asset store since a reader last read it.

use khora_core::asset::{AssetHandle, AssetUUID, Stored};

/// The copies of one store that arrived or went since a reader's last read.
///
/// Each uuid touched since is listed once: in `arrived` with the copy held
/// now, or in `gone`.
#[derive(Debug)]
pub struct AssetChanges<A: Stored> {
    /// The uuids whose copy is new to the reader, each with the copy the store holds now.
    pub arrived: Vec<(AssetUUID, AssetHandle<A>)>,
    /// The uuids touched since whose copy the store does not hold.
    pub gone: Vec<AssetUUID>,
    /// Whether the reader was new or fell behind, so `arrived` lists every stored copy.
    pub resynced: bool,
}
