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

//! The allocation channel from the DCC's cold thread to the scheduler's frame.
//!
//! The DCC publishes each epoch's [`Allocation`] as it decides it; the
//! scheduler takes one at its frame start ([`BudgetChannel::sync`]) and lends
//! it to its agents there, so nothing published is seen in the middle of a
//! frame. A live allocation supersedes whatever live one waits: of several
//! published between two frame starts, the last wins. A replayed one is
//! published [in turn](BudgetChannel::publish_in_turn): each is taken at a
//! frame start of its own, in order, however long the frames.

use khora_core::agent::gorna::protocol::Allocation;
use khora_core::sync::{LockExt, RwLockExt};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, RwLock};

/// A publication: the allocation, and its place among the ones published.
pub(crate) type Publication = (u64, Arc<Allocation>);

#[derive(Default)]
struct BudgetChannelInner {
    /// What waits for a frame start, oldest first.
    waiting: Mutex<Waiting>,
    /// The allocation in force since the last sync.
    current: RwLock<Option<Publication>>,
}

#[derive(Default)]
struct Waiting {
    /// The publications waiting, each flagged `true` if it waits its turn.
    ///
    /// A live one (`false`), if any, is the last.
    queue: VecDeque<(Publication, bool)>,
    /// How many allocations were published, the last one's place.
    count: u64,
}

impl Waiting {
    /// Queues `allocation`; a live one waiting is superseded first.
    fn push(&mut self, allocation: Allocation, in_turn: bool) {
        if self.queue.back().is_some_and(|(_, in_turn)| !in_turn) {
            self.queue.pop_back();
        }
        self.count += 1;
        self.queue
            .push_back(((self.count, Arc::new(allocation)), in_turn));
    }
}

/// The channel between the DCC, which publishes, and the scheduler, which
/// syncs at each frame start and lends.
///
/// Cloneable: both sides hold the same channel.
#[derive(Clone, Default)]
pub struct BudgetChannel {
    inner: Arc<BudgetChannelInner>,
}

impl BudgetChannel {
    /// Creates a channel no allocation was published on yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Publishes the allocation the DCC decided, from the cold thread.
    ///
    /// Non-blocking. The last one published before a [`sync`](Self::sync)
    /// supersedes the live ones before it.
    pub fn publish(&self, allocation: Allocation) {
        self.inner.waiting.lock_recovered().push(allocation, false);
    }

    /// Publishes a replayed allocation that waits its turn, from the cold thread.
    ///
    /// It is taken at a frame start of its own, after the ones published in
    /// turn before it; no later publication supersedes it.
    pub fn publish_in_turn(&self, allocation: Allocation) {
        self.inner.waiting.lock_recovered().push(allocation, true);
    }

    /// Returns whether `other` is this very channel (a clone of it), not one alike.
    pub(crate) fn is(&self, other: &BudgetChannel) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }

    /// Withdraws the replayed allocations still waiting their turn, from the cold thread.
    ///
    /// A stopped replay lends no more of its epochs; a live one waiting stays.
    pub(crate) fn withdraw_in_turn(&self) {
        self.inner
            .waiting
            .lock_recovered()
            .queue
            .retain(|(_, in_turn)| !in_turn);
    }

    /// Returns whether a publication waits for a frame start to take it.
    pub(crate) fn waiting(&self) -> bool {
        !self.inner.waiting.lock_recovered().queue.is_empty()
    }

    /// Puts the oldest publication waiting in force; called at a frame start.
    ///
    /// With nothing new, the one in force stays.
    pub fn sync(&self) {
        let _ = self.take();
    }

    /// Syncs like [`sync`](Self::sync), returning the publication taken and
    /// whether it waited its turn.
    ///
    /// A publication carries its place among the ones published, so two
    /// publications of one allocation are still two.
    pub(crate) fn take(&self) -> Option<(Publication, bool)> {
        let next = self.inner.waiting.lock_recovered().queue.pop_front()?;
        *self.inner.current.write_recovered() = Some(next.0.clone());
        Some(next)
    }

    /// Returns, on the hot thread, the allocation in force since the last
    /// [`sync`](Self::sync), if any.
    pub fn latest(&self) -> Option<Arc<Allocation>> {
        self.inner
            .current
            .read_recovered()
            .as_ref()
            .map(|(_, allocation)| Arc::clone(allocation))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use khora_core::agent::gorna::protocol::{Epoch, Trigger};

    impl BudgetChannel {
        /// Runs `during` while nothing can be published, withdrawn nor taken.
        pub(crate) fn held<R>(&self, during: impl FnOnce() -> R) -> R {
            let _waiting = self.inner.waiting.lock_recovered();
            during()
        }
    }

    fn allocation(epoch: u64) -> Allocation {
        Allocation {
            epoch: Epoch(epoch),
            trigger: Trigger::Refresh,
            envelopes: Vec::new(),
            pins: Vec::new(),
            allowed: Vec::new(),
            price: None,
            lever: false,
            late: Vec::new(),
        }
    }

    /// **A publication waits until a frame start takes it.**
    #[test]
    fn a_publication_waits_until_a_frame_start_takes_it() {
        let channel = BudgetChannel::default();
        assert!(!channel.waiting(), "nothing published");

        channel.publish(allocation(1));
        assert!(channel.waiting(), "published, not yet taken");
        channel.sync();
        assert!(!channel.waiting(), "taken at the frame start");
    }

    /// **The hot side sees the latest allocation as of its last sync.**
    ///
    /// What the DCC publishes waits for the next sync, so a frame reads one
    /// allocation from its start to its end; of two published between two
    /// syncs, the later wins.
    #[test]
    fn the_hot_side_sees_the_latest_allocation_as_of_its_last_sync() {
        let channel = BudgetChannel::default();
        assert!(channel.latest().is_none(), "nothing published yet");

        channel.publish(allocation(1));
        assert!(channel.latest().is_none(), "published, not yet synced");
        channel.sync();
        assert_eq!(channel.latest().map(|a| a.epoch), Some(Epoch(1)));

        channel.publish(allocation(2));
        channel.publish(allocation(3));
        assert_eq!(
            channel.latest().map(|a| a.epoch),
            Some(Epoch(1)),
            "until the next sync, the frame keeps the one it started with"
        );
        channel.sync();
        assert_eq!(
            channel.latest().map(|a| a.epoch),
            Some(Epoch(3)),
            "the last published wins"
        );

        channel.sync();
        assert_eq!(
            channel.latest().map(|a| a.epoch),
            Some(Epoch(3)),
            "a sync with nothing new keeps the allocation in force"
        );
    }
}
