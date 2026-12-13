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

//! [`PendingCopies`]: the copies made in a pass and not landed yet, kept in the asset store by ticket.

use std::collections::HashMap;
use std::sync::Mutex;

use khora_core::asset::{AssetHandle, Stored};
use khora_core::sync::LockExt;

use crate::residency::runner::Ticket;

/// The copies of `T` made in a pass and not landed yet, each under its ticket.
///
/// Its lock is a leaf.
pub struct PendingCopies<T: Stored> {
    copies: Mutex<HashMap<Ticket, AssetHandle<T>>>,
}

impl<T: Stored> Default for PendingCopies<T> {
    fn default() -> Self {
        Self {
            copies: Mutex::new(HashMap::new()),
        }
    }
}

impl<T: Stored> PendingCopies<T> {
    /// Keeps `copy` under `ticket` until it lands or is retired.
    pub(crate) fn park(&self, ticket: Ticket, copy: AssetHandle<T>) {
        self.copies.lock_recovered().insert(ticket, copy);
    }

    /// Returns the copy made under `ticket`, if it has not landed nor been retired.
    pub(crate) fn get(&self, ticket: Ticket) -> Option<AssetHandle<T>> {
        self.copies.lock_recovered().get(&ticket).cloned()
    }

    /// Forgets the copy under `ticket`: it landed, or was retired.
    pub(crate) fn unpark(&self, ticket: Ticket) {
        self.copies.lock_recovered().remove(&ticket);
    }
}

#[cfg(test)]
mod tests {
    use khora_core::asset::{AssetHandle, Stored};

    use super::PendingCopies;
    use crate::residency::Ticket;

    struct Swatch(u32);

    impl Stored for Swatch {}

    #[test]
    fn a_parked_copy_is_read_by_its_ticket_until_unparked() {
        let pending = PendingCopies::<Swatch>::default();
        let ticket = Ticket::next();
        pending.park(ticket, AssetHandle::new(Swatch(3)));
        assert_eq!(pending.get(ticket).map(|copy| copy.0), Some(3));
        assert!(pending.get(Ticket::next()).is_none());
        pending.unpark(ticket);
        assert!(pending.get(ticket).is_none());
    }
}
