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

use khora_core::asset::NamedAsset;
use khora_data::assets::AssetValueRegistration;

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
            if (binding.holds)(&self.store, uuid) {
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
