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

//! What a round decided, or the recorded epoch that stands for one.

use khora_core::agent::gorna::protocol::Envelope;
use khora_core::agent::gorna::{AgentId, EpochDecision, EpochRecord};

use super::round_paths::RoundPaths;

/// The decision in force: a round or a reissued record replaces it whole.
#[derive(Debug, Clone)]
pub(super) struct Decided {
    /// What was decided, with its reasons.
    pub(super) decision: EpochDecision,
    /// A live round's critical paths; a reissued record has none.
    pub(super) paths: Option<RoundPaths>,
}

impl Decided {
    /// Returns what `record` decided, with no critical paths.
    pub(super) fn reissued(record: &EpochRecord) -> Self {
        Self {
            decision: record.decision.clone(),
            paths: None,
        }
    }

    /// Returns the envelope `agent` holds from the allocation in force.
    pub(super) fn kept(&self, agent: AgentId) -> Option<Envelope> {
        (self.decision.allocation.envelopes.iter())
            .find(|(id, _)| *id == agent)
            .map(|(_, envelope)| *envelope)
    }
}
