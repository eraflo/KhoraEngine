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

//! [`LandedTickets`]: the generation each copy made in a pass landed with, at the boundary landing it.

use std::collections::HashMap;
use std::sync::Mutex;

use khora_core::sync::LockExt;

use crate::residency::runner::Ticket;

/// The generation each ticket landed with at the boundary being landed.
///
/// A pass lands in order, so a copy chained on a ticket finds it here; the
/// boundary forgets them all once its copies are landed. Its lock is a leaf.
#[derive(Default)]
pub struct LandedTickets {
    landed: Mutex<HashMap<Ticket, u64>>,
}

impl LandedTickets {
    /// Records that the copy made under `ticket` landed with `generation`.
    pub(crate) fn record(&self, ticket: Ticket, generation: u64) {
        self.landed.lock_recovered().insert(ticket, generation);
    }

    /// Returns the generation the copy made under `ticket` landed with, if it landed.
    pub(crate) fn generation(&self, ticket: Ticket) -> Option<u64> {
        self.landed.lock_recovered().get(&ticket).copied()
    }

    /// Forgets every ticket: the boundary's copies are landed.
    pub(crate) fn clear(&self) {
        self.landed.lock_recovered().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::LandedTickets;
    use crate::residency::Ticket;

    #[test]
    fn a_landed_ticket_gives_its_generation_until_cleared() {
        let landed = LandedTickets::default();
        let ticket = Ticket::next();
        assert_eq!(landed.generation(ticket), None);
        landed.record(ticket, 4);
        assert_eq!(landed.generation(ticket), Some(4));
        landed.clear();
        assert_eq!(landed.generation(ticket), None);
    }
}
