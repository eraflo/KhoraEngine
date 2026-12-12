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

//! [`CopyRequest`]: a device copy the runner files, made off the frame by the `loading` family.

use khora_core::asset::AssetUUID;
use khora_core::event::{Channel, Supersedes, WhenFull};

use super::MadeWith;

/// How many copy requests wait for the `loading` family before a new one is refused.
pub const COPY_BACKLOG: usize = 4096;

/// A device copy to make off the frame: the source of `uuid` at `generation`,
/// on the dependencies' device copies `with`, by the residency `residency`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyRequest {
    /// The asset the copy is made from.
    pub uuid: AssetUUID,
    /// The residency that makes it, by name.
    pub residency: &'static str,
    /// The generation of the source the copy is made from.
    pub generation: u64,
    /// The dependencies' device copies it is made on, each at its generation.
    pub with: MadeWith,
}

impl Supersedes for CopyRequest {}

impl CopyRequest {
    /// Returns the channel the runner files copy requests on, holding at most [`COPY_BACKLOG`].
    ///
    /// A request filed while it is full is refused, and filed again on the runner's next run.
    pub fn channel() -> Channel<CopyRequest> {
        Channel::bounded(COPY_BACKLOG, WhenFull::Reject)
    }
}
