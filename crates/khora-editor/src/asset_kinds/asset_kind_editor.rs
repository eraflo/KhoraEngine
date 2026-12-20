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

//! [`AssetKindEditor`], what the editor does with an asset of one kind.

use khora_sdk::khora_core::asset::AssetKind;

use super::{Assign, Open, Place};

/// What the editor does with an asset of one kind, registered through `inventory::submit!`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct AssetKindEditor {
    /// The kind it is for.
    pub kind: AssetKind,
    /// What opening (double-clicking) the asset does.
    pub open: Open,
    /// What a drop into the scene makes, `None` when the kind places nothing.
    pub place: Option<Place>,
    /// What a drop on an entity gives it, `None` when the kind gives nothing.
    pub assign: Option<Assign>,
}

inventory::collect!(AssetKindEditor);
