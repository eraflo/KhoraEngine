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

//! [`Redeclared`], a script's component whose declaration changed after the level was saved.

use serde::{Deserialize, Serialize};

use super::Digest;
use crate::scene::declared::{declaration_to_record, DeclaredRecord};
use crate::scene::declared_cells::default_of;

/// A component the sheet declares otherwise than the level it was taken against did.
///
/// It tells which of the two is the newer at the load. A level that still declares it
/// as it did has not been saved since, so the sheet's declaration is the scripts'
/// later one; a level that declares it otherwise has, and its own is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Redeclared {
    /// The component's name.
    pub component: String,
    /// The digest of the level's declaration.
    pub below: Digest,
}

impl Redeclared {
    /// Returns the digest `declared` is known by, whichever encoding it was read from.
    pub(super) fn digest(declared: &DeclaredRecord) -> Digest {
        let mut declared = declared.clone();
        for field in &mut declared.fields {
            field.default = default_of(field);
        }
        Digest::of(&declaration_to_record(&declared))
    }
}
