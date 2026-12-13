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

//! [`Ticket`]: the name of a copy made in a pass, by which the copies chained on it find it until it lands.

use std::sync::atomic::{AtomicU64, Ordering};

/// The first value a ticket never goes below: no store gives a generation that high.
const FLOOR: u64 = 1 << 63;

/// The next ticket handed out, counting down from the top.
static NEXT: AtomicU64 = AtomicU64::new(u64::MAX);

/// A copy made in a pass and not landed yet: unique, so a copy chained on it reads that copy and no other.
///
/// A copy chained on it records it among the dependencies it is made with, in
/// place of a generation: tickets count down from the top, generations up
/// from zero, so the two never meet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ticket(u64);

impl Ticket {
    /// Returns a ticket no other ticket of the process equals.
    pub fn next() -> Self {
        Self(NEXT.fetch_sub(1, Ordering::Relaxed))
    }

    /// Returns the ticket a recorded generation stands for, if it is one.
    pub(crate) fn in_place_of(generation: u64) -> Option<Self> {
        (generation >= FLOOR).then_some(Self(generation))
    }

    /// Returns the value recorded in place of the generation the copy lands with.
    pub(crate) fn as_generation(self) -> u64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::Ticket;

    #[test]
    fn each_ticket_differs_from_every_other() {
        let tickets: HashSet<Ticket> = (0..64).map(|_| Ticket::next()).collect();
        assert_eq!(tickets.len(), 64, "a ticket was handed out twice");
    }

    #[test]
    fn a_ticket_stands_in_place_of_a_generation_no_store_gives() {
        let ticket = Ticket::next();
        assert_eq!(Ticket::in_place_of(ticket.as_generation()), Some(ticket));
        assert_eq!(Ticket::in_place_of(1), None);
    }
}
