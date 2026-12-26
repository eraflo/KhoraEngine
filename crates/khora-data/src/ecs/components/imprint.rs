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

use khora_core::asset::AssetUUID;
use khora_macros::Component;

/// Marks the root of an imprint, whose entities under it are the stamp's.
///
/// Placed by the tools when a stamp is instantiated; a scene saves the
/// imprint as this link and its overrides, not as the stamp's entities.
/// See the book: concepts/stamps.md, "A link, not a copy".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Component)]
#[component(domain = Spatial, provenance = ToolAuthored)]
pub struct Imprint {
    /// The stamp this imprint was made from.
    pub stamp: AssetUUID,
}
