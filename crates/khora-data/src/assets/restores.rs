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

//! [`Restores`]: the shed copies a reader needs back, asked of whoever reads them again.

use std::sync::Mutex;

use khora_core::asset::{AssetKind, AssetUUID};
use khora_core::sync::LockExt;

/// The shed copies asked back, each by uuid and kind, until they are taken.
///
/// A ledger of the [`AssetStore`](super::AssetStore): a residency finding its
/// source shed asks here, and the asset resolver takes what was asked.
#[derive(Debug, Default)]
pub struct Restores {
    /// What was asked since the last take, in the order asked, each once.
    asked: Mutex<Vec<(AssetUUID, AssetKind)>>,
}

impl Restores {
    /// Asks for the shed copy of `uuid`, of `kind`, to be read again.
    pub fn request(&self, uuid: AssetUUID, kind: AssetKind) {
        let mut asked = self.asked.lock_recovered();
        if !asked.contains(&(uuid, kind)) {
            asked.push((uuid, kind));
        }
    }

    /// Returns whether the shed copy of `uuid` is asked back.
    pub fn is_asked(&self, uuid: AssetUUID) -> bool {
        self.asked
            .lock_recovered()
            .iter()
            .any(|(asked, _)| *asked == uuid)
    }

    /// Returns every restore asked since the last take, leaving them asked.
    pub fn asked(&self) -> Vec<(AssetUUID, AssetKind)> {
        self.asked.lock_recovered().clone()
    }

    /// Takes every restore asked since the last take, each once.
    pub fn take(&self) -> Vec<(AssetUUID, AssetKind)> {
        std::mem::take(&mut *self.asked.lock_recovered())
    }
}

#[cfg(test)]
mod tests {
    use khora_core::asset::kinds;

    use super::*;

    /// **What is asked is taken once, each uuid once.**
    #[test]
    fn a_restore_asked_is_taken_once() {
        let restores = Restores::default();
        let [rock, moss] = [AssetUUID::new_v5("rock"), AssetUUID::new_v5("moss")];

        restores.request(rock, kinds::TEXTURE);
        restores.request(moss, kinds::MESH);
        restores.request(rock, kinds::TEXTURE);

        let mut taken = restores.take();
        taken.sort();
        let mut expected = vec![(rock, kinds::TEXTURE), (moss, kinds::MESH)];
        expected.sort();
        assert_eq!(taken, expected, "each asked once, however often");
        assert!(restores.take().is_empty(), "taken once");
    }

    /// **A restore asked stays asked until it is taken.**
    #[test]
    fn a_restore_is_asked_until_taken() {
        let restores = Restores::default();
        let rock = AssetUUID::new_v5("rock");
        assert!(!restores.is_asked(rock), "nothing asked");

        restores.request(rock, kinds::TEXTURE);
        assert!(restores.is_asked(rock));
        assert_eq!(restores.asked(), vec![(rock, kinds::TEXTURE)], "looked at");
        assert!(restores.is_asked(rock), "looking leaves it asked");

        let _ = restores.take();
        assert!(!restores.is_asked(rock), "taken");
    }
}
