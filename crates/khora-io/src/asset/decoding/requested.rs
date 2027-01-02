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

//! What an [`AssetService::request`](crate::asset::AssetService::request) answers.

use khora_core::asset::{AssetHandle, Stored};

/// The answer to a request for an asset: it is there, it is being decoded
/// off the frame, or its last decode failed and nothing changed since.
pub enum Requested<A: Stored> {
    /// The asset is cached: its handle.
    Ready(AssetHandle<A>),
    /// A decode is filed or under way; ask again on a later frame.
    Pending,
    /// The last decode failed, and no asset changed since.
    Failed,
}
