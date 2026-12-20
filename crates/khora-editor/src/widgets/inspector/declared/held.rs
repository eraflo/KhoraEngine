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

//! [`Held`], what an asset slot holds.

use khora_sdk::khora_core::asset::AssetUUID;

/// What an asset slot holds, whatever value it is drawn for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Held<'v> {
    /// No asset: an optional reference set to none.
    None,
    /// The project's asset of this uuid.
    Asset(AssetUUID),
    /// A value the reference holds itself, by its form's name ("Procedural",
    /// "Inline").
    Local(&'v str),
    /// A value made by code while the game runs, by its uuid.
    Made(AssetUUID),
}
