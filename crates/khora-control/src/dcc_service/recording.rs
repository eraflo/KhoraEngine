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

//! The journal of the epochs the DCC opens while it is recorded.

use khora_core::agent::gorna::{DecisionTrace, EpochRecord};
use std::time::Instant;

/// The epochs recorded, and when the recording that runs began.
#[derive(Debug, Default)]
pub(super) struct Recording {
    /// When it began; `None` while none runs.
    since: Option<Instant>,
    trace: DecisionTrace,
}

impl Recording {
    /// Begins a recording at `now`, emptying the trace of the one before.
    pub(super) fn start(&mut self, now: Instant) {
        self.since = Some(now);
        self.trace = DecisionTrace::default();
    }

    /// Stops the recording and returns its trace, which it keeps.
    pub(super) fn stop(&mut self) -> DecisionTrace {
        self.since = None;
        self.trace.clone()
    }

    /// Returns when the recording began, `None` while none runs.
    pub(super) fn since(&self) -> Option<Instant> {
        self.since
    }

    /// Returns the epochs recorded so far, those of the last recording once stopped.
    pub(super) fn trace(&self) -> &DecisionTrace {
        &self.trace
    }

    /// Appends `record` when the recording begun at `since` still runs.
    ///
    /// Returns whether it was kept.
    pub(super) fn push(&mut self, since: Instant, record: EpochRecord) -> bool {
        let runs = self.since == Some(since);
        if runs {
            self.trace.epochs.push(record);
        }
        runs
    }
}
