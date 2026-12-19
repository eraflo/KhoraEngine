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

//! The requests by kind: an asset a reference names, asked of the service
//! without its Rust type.

use std::any::TypeId;

use khora_core::asset::{AssetUUID, NamedAsset};
use khora_data::assets::{AssetValueRegistration, Restores};

use super::AssetService;
use crate::asset::RequestState;

impl AssetService {
    /// Returns whether the asset `asset` names is in the store, else files its decode off the frame.
    ///
    /// A kind whose values have no type answers [`Failed`](RequestState::Failed).
    /// An asset no file of the index holds is served by the store's copy (a
    /// value made in code, named by a value that names it by uuid alone).
    pub fn request_named(&mut self, asset: NamedAsset) -> RequestState {
        let NamedAsset { uuid, kind, .. } = asset;
        if let Some(binding) = AssetValueRegistration::of_kind(kind) {
            let key = (uuid, (binding.value)());
            if !self.current.contains(&key)
                && !self.failed.contains(&key)
                && self.reader.index.get_metadata(&uuid).is_none()
                && (binding.holds)(&self.store, uuid)
            {
                return RequestState::Ready;
            }
        }
        self.decode_named(asset)
    }

    /// Files the decode of the shed copy `asset` names, to be put back in the store.
    ///
    /// A copy whose file did not change since it was served is restored under
    /// its generation; one whose file changed lands as a new value.
    /// An asset no file of the index holds (a local source) is not filed.
    pub fn request_restore(&mut self, asset: NamedAsset) {
        let NamedAsset { uuid, kind, .. } = asset;
        let Some(binding) = AssetValueRegistration::of_kind(kind) else {
            log::warn!("asset {uuid}: the kind `{kind}` has no value to restore");
            return;
        };
        if self.reader.index.get_metadata(&uuid).is_none() {
            return;
        }
        let key = (uuid, (binding.value)());
        // A file that failed to decode fails again until it changes, and its
        // change decodes it as a new value.
        if self.failed.contains(&key) {
            return;
        }
        if self.current.contains(&key) {
            self.restoring.insert(key);
        }
        self.file_decode(key);
    }

    /// Asks back each shed copy whose restore was filed but is not pending.
    ///
    /// A full backlog refused it, or a new index or decode channel dropped it.
    pub(crate) fn ask_lost_restores_again(&mut self) {
        let lost: Vec<(AssetUUID, TypeId)> = self
            .restoring
            .iter()
            .filter(|key| !self.pending.contains(key))
            .copied()
            .collect();
        for key in lost {
            self.restoring.remove(&key);
            let (uuid, type_id) = key;
            if let Some(binding) = AssetValueRegistration::of_value(type_id) {
                if (binding.is_shed)(&self.store, uuid) {
                    self.store.ledger::<Restores>().request(uuid, binding.kind);
                }
            }
        }
    }

    /// Returns whether the store holds the current value of `asset`, else files its decode off the frame.
    ///
    /// As [`request_named`](Self::request_named), without serving a copy no
    /// file of the index holds: so it says whether a reloaded asset's new
    /// value landed, as `asset_reload` asks.
    pub(crate) fn decode_named(&mut self, asset: NamedAsset) -> RequestState {
        let NamedAsset { uuid, kind, .. } = asset;
        let Some(binding) = AssetValueRegistration::of_kind(kind) else {
            log::warn!("asset {uuid}: the kind `{kind}` has no value to decode");
            return RequestState::Failed;
        };
        let key = (uuid, (binding.value)());
        if self.current.contains(&key) {
            // A copy shed is still the current value: its bytes come back on a restore.
            if (binding.holds)(&self.store, uuid) || (binding.is_shed)(&self.store, uuid) {
                return RequestState::Ready;
            }
            self.current.remove(&key);
        }
        if self.failed.contains(&key) {
            return RequestState::Failed;
        }
        self.file_decode(key);
        RequestState::Pending
    }
}
