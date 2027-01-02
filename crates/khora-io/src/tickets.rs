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

//! Work filed by ticket, in flight until its outcome lands.

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use khora_core::event::{Channel, Supersedes};
use khora_core::sync::LockExt;

/// The tickets of one kind of work: those in flight, each with what is kept of it
/// meanwhile, and the outcomes landed and not taken.
///
/// Its lock is a leaf: held only to file, look up or take, never across a call out.
pub(crate) struct TicketBoard<T, F, O> {
    numbered: fn(u64) -> T,
    next: AtomicU64,
    // Whole after every write: read through the poison.
    tickets: Mutex<Tickets<T, F, O>>,
}

impl<T: Copy + Ord + Hash, F, O> TicketBoard<T, F, O> {
    /// Creates a board with nothing filed, each ticket `numbered` from 1 on.
    pub(crate) fn new(numbered: fn(u64) -> T) -> Self {
        Self {
            numbered,
            next: AtomicU64::new(1),
            tickets: Mutex::new(Tickets {
                in_flight: BTreeMap::new(),
                landed: HashMap::new(),
            }),
        }
    }

    /// Returns a ticket no work has.
    pub(crate) fn ticket(&self) -> T {
        (self.numbered)(self.next.fetch_add(1, Ordering::Relaxed))
    }

    /// Returns the ticket the next work takes.
    pub(crate) fn upcoming(&self) -> T {
        (self.numbered)(self.next.load(Ordering::Relaxed))
    }

    /// Puts new work in flight, with `kept`, and returns its ticket.
    pub(crate) fn take_up(&self, kept: F) -> T {
        let mut tickets = self.lock();
        let ticket = self.ticket();
        tickets.in_flight.insert(ticket, kept);
        ticket
    }

    /// Puts new work in flight alone, and returns its ticket: `superseded` lands for all the
    /// rest, whichever thread filed it.
    pub(crate) fn take_up_alone(&self, kept: F, superseded: impl Fn() -> O) -> T {
        let mut tickets = self.lock();
        tickets.withdraw(|_| true, superseded);
        let ticket = self.ticket();
        tickets.in_flight.insert(ticket, kept);
        ticket
    }

    /// Sends `request` on `requests` as the work of `ticket`, in flight already: whoever takes
    /// it may land it at once.
    ///
    /// One the channel, full, refuses lands `refused`.
    pub(crate) fn send<R: Supersedes>(
        &self,
        ticket: T,
        requests: &Channel<R>,
        request: R,
        refused: impl FnOnce() -> O,
    ) {
        if !requests.send(request) {
            self.land(ticket, refused());
        }
    }

    /// Returns what is in flight and landed, to look up or change.
    pub(crate) fn lock(&self) -> MutexGuard<'_, Tickets<T, F, O>> {
        self.tickets.lock_recovered()
    }

    /// Returns whether the work of `ticket` is still in flight.
    pub(crate) fn is_pending(&self, ticket: T) -> bool {
        self.lock().in_flight.contains_key(&ticket)
    }

    /// Takes the outcome of `ticket`: `None` while in flight, and once taken.
    pub(crate) fn take_outcome(&self, ticket: T) -> Option<O> {
        self.lock().landed.remove(&ticket)
    }

    /// Files `outcome` under `ticket`, whose work ended.
    ///
    /// One that is not in flight keeps the outcome it landed with.
    pub(crate) fn land(&self, ticket: T, outcome: O) {
        let mut tickets = self.lock();
        if tickets.in_flight.remove(&ticket).is_some() {
            tickets.landed.insert(ticket, outcome);
        }
    }
}

/// What a [`TicketBoard`] holds.
pub(crate) struct Tickets<T, F, O> {
    /// In the order filed.
    pub(crate) in_flight: BTreeMap<T, F>,
    pub(crate) landed: HashMap<T, O>,
}

impl<T: Copy + Ord + Hash, F, O> Tickets<T, F, O> {
    /// Lands `outcome` for every work in flight that `is_withdrawn`, by what is kept of it.
    pub(crate) fn withdraw(
        &mut self,
        mut is_withdrawn: impl FnMut(&F) -> bool,
        outcome: impl Fn() -> O,
    ) {
        let Self { in_flight, landed } = self;
        in_flight.retain(|ticket, kept| {
            let is_withdrawn = is_withdrawn(kept);
            if is_withdrawn {
                landed.insert(*ticket, outcome());
            }
            !is_withdrawn
        });
    }
}
