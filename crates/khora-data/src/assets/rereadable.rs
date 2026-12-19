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

//! [`Rereadable`]: the stored values something can read again, by generation.

use std::collections::HashMap;
use std::sync::Mutex;

use khora_core::asset::AssetUUID;
use khora_core::sync::LockExt;

/// The stored values a file or a local source gives back, each at the
/// generation it was stored under.
///
/// A ledger of the [`AssetStore`](super::AssetStore): whoever reads a value
/// from where it lasts (the asset service from a file, the resolver from a
/// local source) marks it as it stores it. A value stored again by anyone
/// else has another generation, which is not marked: only a marked value's
/// bytes are shed, for only it can be put back as it was.
#[derive(Debug, Default)]
pub struct Rereadable {
    /// The generation each value was read under.
    marked: Mutex<HashMap<AssetUUID, u64>>,
}

impl Rereadable {
    /// Marks the value stored under `uuid` at `generation` as one that can be read again.
    pub fn mark(&self, uuid: AssetUUID, generation: u64) {
        self.marked.lock_recovered().insert(uuid, generation);
    }

    /// Returns whether the value under `uuid`, at `generation`, can be read again.
    pub fn can_read_again(&self, uuid: AssetUUID, generation: u64) -> bool {
        self.marked.lock_recovered().get(&uuid) == Some(&generation)
    }

    /// Forgets `uuid`, whose value left the store.
    pub fn forget(&self, uuid: AssetUUID) {
        self.marked.lock_recovered().remove(&uuid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **A value is read again only at the generation it was marked under.**
    #[test]
    fn a_value_can_be_read_again_only_as_it_was_marked() {
        let rereadable = Rereadable::default();
        let rock = AssetUUID::new_v5("rock");
        assert!(!rereadable.can_read_again(rock, 1), "nothing is marked");

        rereadable.mark(rock, 1);
        assert!(rereadable.can_read_again(rock, 1));
        assert!(
            !rereadable.can_read_again(rock, 2),
            "stored again by someone else: not what was read"
        );

        rereadable.forget(rock);
        assert!(!rereadable.can_read_again(rock, 1), "forgotten");
    }
}
