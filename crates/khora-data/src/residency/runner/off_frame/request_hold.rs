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

//! [`RequestHold`]: a copy request out of the runner, until it is dropped.

use std::sync::Arc;

use crate::residency::runner::RequestsOut;

/// Keeps one request counted in its residency's [`RequestsOut`] while it lives.
///
/// It travels with the request and then its made copy, so whatever ends the
/// request (landing, abandon, a full channel, a dropped mailbox) ends the hold.
/// A clone is another request out, made with the same copies.
pub(crate) struct RequestHold {
    out: Arc<RequestsOut>,
    id: u64,
}

impl RequestHold {
    /// Returns the hold of the request `id` in `out`.
    pub(in crate::residency::runner) fn new(out: Arc<RequestsOut>, id: u64) -> Self {
        Self { out, id }
    }
}

impl Clone for RequestHold {
    fn clone(&self) -> Self {
        self.out.hold(self.out.with_of(self.id))
    }
}

impl Drop for RequestHold {
    fn drop(&mut self) {
        self.out.release(self.id);
    }
}

impl std::fmt::Debug for RequestHold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RequestHold").field("id", &self.id).finish()
    }
}
