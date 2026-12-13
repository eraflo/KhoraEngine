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

//! [`RequestsOut`]: what each copy request out of the runner is made with.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use khora_core::asset::AssetUUID;
use khora_core::sync::LockExt;

use crate::residency::runner::{MadeWith, RequestHold};

/// The dependencies' copies each request of a residency out of the runner is
/// made with, from its filing until it lands or is abandoned.
///
/// A request is out while its [`RequestHold`] lives: in the channel, in the
/// kind of work making it, staged as its copy. Filing the copy again, or the
/// runner forgetting it, does not end it.
#[derive(Default)]
pub(crate) struct RequestsOut {
    next: AtomicU64,
    held: Mutex<HashMap<u64, MadeWith>>,
}

impl RequestsOut {
    /// Returns the hold of a request made with `with`, out until the hold is dropped.
    pub(crate) fn hold(self: &Arc<Self>, with: MadeWith) -> RequestHold {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.held.lock_recovered().insert(id, with);
        RequestHold::new(Arc::clone(self), id)
    }

    /// Returns whether a request out is made with the copy of `dependency` at `generation`.
    pub(crate) fn made_with(&self, dependency: AssetUUID, generation: u64) -> bool {
        self.held
            .lock_recovered()
            .values()
            .any(|with| with.contains(&(dependency, generation)))
    }

    /// Ends the request `id`.
    pub(in crate::residency::runner) fn release(&self, id: u64) {
        self.held.lock_recovered().remove(&id);
    }

    /// Returns what the request `id` is made with.
    pub(in crate::residency::runner) fn with_of(&self, id: u64) -> MadeWith {
        self.held
            .lock_recovered()
            .get(&id)
            .cloned()
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use khora_core::asset::AssetUUID;

    use super::RequestsOut;

    #[test]
    fn a_request_is_out_while_its_hold_lives_and_each_clone_is_one_more() {
        let out = Arc::new(RequestsOut::default());
        let dependency = AssetUUID::new();
        let hold = out.hold(vec![(dependency, 2)]);
        assert!(out.made_with(dependency, 2));
        assert!(!out.made_with(dependency, 3));
        let clone = hold.clone();
        drop(hold);
        assert!(out.made_with(dependency, 2), "the clone is still out");
        drop(clone);
        assert!(!out.made_with(dependency, 2), "no request is out");
    }
}
