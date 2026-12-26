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

//! [`TraitColumn`], one value of one component, across the entities that moved it.

use khora_core::ecs::PersistentId;

use super::leaf_path::LeafPath;
use crate::scene::record::{Digest, Record};

/// The entities whose value at one leaf of one component differs from the level's.
///
/// `below` and `values` hold one item per row; `was` too, or none.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TraitColumn {
    /// The component, by name.
    pub component: String,
    /// The leaf inside it; empty for the whole component.
    pub path: LeafPath,
    /// The entities, by identity.
    pub rows: Vec<PersistentId>,
    /// The digest of the level's value, when the sheet was taken.
    pub below: Vec<Digest>,
    /// The value each entity holds.
    pub values: Vec<Record>,
    /// The level's value when the sheet was taken, for a rule that computes with it.
    pub was: Vec<Record>,
}
