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
use khora_core::sync::LockExt;

use super::{FormIndex, MadeFrom};

/// What each copy of the residency `R` is made from: its source and the
/// dependencies' copies, its form, and the base a derived form is made on.
pub(crate) struct Lineage<R: Residency> {
    /// What each copy was made from, and which wait.
    pub(crate) made: Mutex<MadeFrom<R>>,
    /// The source and form of each copy made in a form other than its base.
    pub(crate) forms: Mutex<FormIndex<R>>,
    /// The base copy each derived form is made on, from the moment it is asked.
    pub(crate) bases: Mutex<HashMap<AssetUUID, AssetUUID>>,
    /// How many copies, recorded made, in flight or superseded, were made with
    /// each dependency's copy at each generation.
    uses: Mutex<HashMap<(AssetUUID, u64), usize>>,
}

impl<R: Residency> Default for Lineage<R> {
    fn default() -> Self {
        Self {
            made: Mutex::new(MadeFrom::default()),
            forms: Mutex::new(FormIndex::default()),
            bases: Mutex::new(HashMap::new()),
            uses: Mutex::new(HashMap::new()),
        }
    }
}

impl<R: Residency> Lineage<R> {
    /// Returns how many copies of `R`, recorded made, in flight or superseded,
    /// were made with the copy of `dependency` at `generation`.
    pub(crate) fn uses(&self, dependency: AssetUUID, generation: u64) -> usize {
        self.uses
            .lock_recovered()
            .get(&(dependency, generation))
            .copied()
            .unwrap_or(0)
    }

    /// Returns the whole uses count: for each dependency's copy at each generation, its uses.
    #[cfg(test)]
    pub(crate) fn counted_uses(&self) -> HashMap<(AssetUUID, u64), usize> {
        self.uses.lock_recovered().clone()
    }

    /// Counts one more copy made with each of `with`.
    pub(crate) fn gain(&self, with: &[(AssetUUID, u64)]) {
        if with.is_empty() {
            return;
        }
        let mut uses = self.uses.lock_recovered();
        for used in with {
            *uses.entry(*used).or_insert(0) += 1;
        }
    }

    /// Counts one copy fewer made with each of `with`.
    pub(crate) fn lose(&self, with: &[(AssetUUID, u64)]) {
        if with.is_empty() {
            return;
        }
        let mut uses = self.uses.lock_recovered();
        for used in with {
            if let Some(count) = uses.get_mut(used) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    uses.remove(used);
                }
            }
        }
    }
}
