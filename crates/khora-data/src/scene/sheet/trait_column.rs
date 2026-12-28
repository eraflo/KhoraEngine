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
use serde::{Deserialize, Serialize};

use super::leaf_path::LeafPath;
use crate::scene::record::{Digest, Record};

/// The entities whose value at one leaf of one component differs from the level's.
///
/// `below` and `values` hold one item per row; `was` too, or none.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Written")]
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
    /// The level's value when the sheet was taken, for a rule that computes with it
    /// and for a value that refers to an entity.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub was: Vec<Record>,
}

impl TraitColumn {
    /// Checks that each row has its digest and its value, and that all or none has its former one.
    ///
    /// # Errors
    /// The lengths, when they differ.
    pub(in crate::scene) fn check(&self) -> Result<(), String> {
        let rows = self.rows.len();
        let whole = self.below.len() == rows
            && self.values.len() == rows
            && (self.was.is_empty() || self.was.len() == rows);
        if whole {
            return Ok(());
        }
        Err(format!(
            "the values of `{}` at `{}`: {} digests, {} values and {} former values for {rows} rows",
            self.component,
            self.path,
            self.below.len(),
            self.values.len(),
            self.was.len(),
        ))
    }
}

impl TryFrom<Written> for TraitColumn {
    type Error = String;

    fn try_from(written: Written) -> Result<Self, String> {
        let column = TraitColumn {
            component: written.component,
            path: written.path,
            rows: written.rows,
            below: written.below,
            values: written.values,
            was: written.was,
        };
        column.check()?;
        Ok(column)
    }
}

/// A column as a file holds it, its lengths not checked yet.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    component: String,
    path: LeafPath,
    rows: Vec<PersistentId>,
    below: Vec<Digest>,
    values: Vec<Record>,
    #[serde(default)]
    was: Vec<Record>,
}
