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

//! [`Followed`], what one reader learned from a kind's store since its last read.

use khora_core::asset::{AssetUUID, NamedAsset};

/// What one reader of a kind's store learned since its last read.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Followed {
    /// The assets the values that landed or were replaced cannot be made without.
    pub dependencies: Vec<NamedAsset>,
    /// The uuids whose copy went.
    pub gone: Vec<AssetUUID>,
    /// Whether the reader is new or fell behind, and must read the whole store.
    pub resynced: bool,
}
