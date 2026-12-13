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

//! [`Lineage`]: what each copy of a residency is made from.

use std::collections::HashMap;
use std::sync::Mutex;

use khora_core::asset::AssetUUID;
use khora_core::residency::Residency;

use super::{FormIndex, MadeFrom};

/// What each copy of the residency `R` is made from: its source and the
/// dependencies' copies, its form, and the base a derived form is made on.
pub(crate) struct Lineage<R: Residency> {
    /// What each copy was made from, and which wait.
    pub(crate) made: Mutex<MadeFrom<R>>,
    /// The source and form of each copy made in a form other than its base.
    pub(crate) forms: Mutex<FormIndex<R>>,
    /// The base copy each derived form is made on, as its runner last found it.
    pub(crate) bases: Mutex<HashMap<AssetUUID, AssetUUID>>,
}

impl<R: Residency> Default for Lineage<R> {
    fn default() -> Self {
        Self {
            made: Mutex::new(MadeFrom::default()),
            forms: Mutex::new(FormIndex::default()),
            bases: Mutex::new(HashMap::new()),
        }
    }
}
