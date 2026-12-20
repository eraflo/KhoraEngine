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

//! [`AssetPath`], where an asset reference sits in a type's saved form.

use khora_core::asset::AssetKind;

use super::AssetStep;

/// Where an asset reference sits in a type's saved form, and the kind it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetPath {
    /// The steps from the type's root to the reference, outermost first; none
    /// when the type is itself a reference.
    pub steps: Vec<AssetStep>,
    /// The kind of asset the reference names.
    pub kind: AssetKind,
}
