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

//! The frames run since the last epoch, kept for the journal that sums them up.

use khora_core::agent::gorna::FrameSummary;
use std::time::{Duration, Instant};

/// The critical paths of the frames run since the last epoch, for one journal.
#[derive(Debug, Default)]
pub(super) struct EpochFrames {
    /// When the journal followed began; `None` while no decision is recorded.
    journal: Option<Instant>,
    times: Vec<Duration>,
}

impl EpochFrames {
    /// Follows the journal begun at `journal`: another than the one followed starts from no frame.
    pub(super) fn follow(&mut self, journal: Option<Instant>) {
        if journal != self.journal {
            self.journal = journal;
            self.times.clear();
        }
    }

    /// Adds a frame of `critical` path, ignored while no journal is followed.
    pub(super) fn push(&mut self, critical: Duration) {
        if self.journal.is_some() {
            self.times.push(critical);
        }
    }

    /// Forgets the frames kept; the journal stays followed.
    pub(super) fn clear(&mut self) {
        self.times.clear();
    }

    /// Sums up the frames kept, counting those over `target`, and forgets them.
    pub(super) fn take(&mut self, target: Duration) -> FrameSummary {
        let times = std::mem::take(&mut self.times);
        let count = times.len() as u32;
        FrameSummary {
            count,
            over_target: times.iter().filter(|time| **time > target).count() as u32,
            worst: times.iter().copied().max().unwrap_or_default(),
            mean: times
                .iter()
                .sum::<Duration>()
                .checked_div(count)
                .unwrap_or_default(),
        }
    }
}
