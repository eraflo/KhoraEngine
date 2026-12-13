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

//! [`Superseded`]: a copy replaced by a newer one, kept while a copy made with it is.

use khora_core::asset::{AssetHandle, AssetUUID};
use khora_core::residency::Residency;

use crate::residency::runner::MadeWith;

/// A copy replaced by a newer one of the same uuid.
///
/// The copies made with it stay in the store, bound to it, until they are
/// made again: it is released once no copy, held, in flight or itself
/// superseded, was made with it.
pub(crate) struct Superseded<R: Residency> {
    /// The uuid it was kept under.
    pub uuid: AssetUUID,
    /// The store generation it had.
    pub generation: u64,
    /// The copy.
    pub copy: AssetHandle<R::Resident>,
    /// The dependencies' copies it was made with, which it keeps in turn.
    pub with: MadeWith,
}

impl<R: Residency> Superseded<R> {
    /// Returns whether it was made with the copy of `dependency` at `generation`.
    pub fn made_with(&self, dependency: AssetUUID, generation: u64) -> bool {
        self.with.contains(&(dependency, generation))
    }
}
