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

//! [`Releases`]: the copies of a residency the maintenance releases.

use std::sync::Mutex;

use khora_core::asset::AssetHandle;
use khora_core::residency::Residency;
use khora_core::sync::LockExt;

use super::Superseded;

/// The copies of the residency `R` out of the store, released by the maintenance.
pub(crate) struct Releases<R: Residency> {
    /// The copies taken out of the store, released at the next maintenance.
    pub(crate) retired: Mutex<Vec<AssetHandle<R::Resident>>>,
    /// The copies replaced by a newer one, kept while a copy made with them is.
    pub(crate) superseded: Mutex<Vec<Superseded<R>>>,
}

impl<R: Residency> Default for Releases<R> {
    fn default() -> Self {
        Self {
            retired: Mutex::new(Vec::new()),
            superseded: Mutex::new(Vec::new()),
        }
    }
}

impl<R: Residency> Releases<R> {
    /// Returns how many copies wait for the next maintenance to be released.
    pub(crate) fn retired_count(&self) -> usize {
        self.retired.lock_recovered().len()
    }

    /// Returns how many replaced copies are kept while a copy made with them is.
    pub(crate) fn superseded_count(&self) -> usize {
        self.superseded.lock_recovered().len()
    }
}
