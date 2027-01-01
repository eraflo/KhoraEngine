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

//! [`ReadForm`], the form an asset reference reads back in.

use khora_core::asset::AssetUUID;

/// The form a compact form holds a reference in, its local source `S`.
pub(super) enum ReadForm<S> {
    Asset(AssetUUID),
    Made(AssetUUID),
    /// A local source by its bytes.
    Local(Vec<u8>),
    /// A local source a record reader handed undecoded, read from its record.
    Source(S),
}
