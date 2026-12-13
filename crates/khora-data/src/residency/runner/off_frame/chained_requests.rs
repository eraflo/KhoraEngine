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

//! [`ChainedRequests`]: the copies chained in a pass, waiting for the pass to make them.

use std::sync::Mutex;

use khora_core::sync::LockExt;

use crate::residency::runner::{CopyDevice, CopyRequest};

/// The copies of the device `D` chained in the pass being made, kept in the asset store.
///
/// Only that device's kind of work drains it, one pass at a time. Its lock is a leaf.
pub struct ChainedRequests<D: CopyDevice> {
    requests: Mutex<Vec<CopyRequest<D>>>,
}

impl<D: CopyDevice> Default for ChainedRequests<D> {
    fn default() -> Self {
        Self {
            requests: Mutex::new(Vec::new()),
        }
    }
}

impl<D: CopyDevice> ChainedRequests<D> {
    /// Queues `request` for the pass.
    pub(crate) fn push(&self, request: CopyRequest<D>) {
        self.requests.lock_recovered().push(request);
    }

    /// Takes every request queued since the last call.
    pub(crate) fn take(&self) -> Vec<CopyRequest<D>> {
        std::mem::take(&mut *self.requests.lock_recovered())
    }
}
