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

use khora_core::agent::gorna::protocol::{Allocation, Envelope, Why};
use khora_core::agent::gorna::{
    AgentId, Correction, DecisionView, EpochRecord, Planning, StrategyId,
};
use std::time::Duration;

use super::round_paths::RoundPaths;

/// The decision in force, with its reasons: a round or a reissued record replaces it whole.
#[derive(Debug, Clone, Default)]
pub(super) struct Decided {
    /// The allocation in force; `None` before any round.
    pub(super) allocation: Option<Allocation>,
    /// The target time for the frame.
    pub(super) target: Duration,
    /// What decided it, and why.
    pub(super) why: Why,
    /// What it planned for beyond its frame.
    pub(super) planning: Planning,
    /// The correction of each offered row.
    pub(super) corrections: Vec<(AgentId, StrategyId, Correction)>,
    /// The row planned for each agent.
    pub(super) planned: Vec<(AgentId, StrategyId)>,
    /// A live round's critical paths; a reissued record has none.
    pub(super) paths: Option<RoundPaths>,
}

impl Decided {
    /// Returns what `record` decided, with no critical paths.
    pub(super) fn reissued(record: &EpochRecord) -> Self {
        Self {
            allocation: Some(record.allocation.clone()),
            target: record.target,
            why: record.why.clone(),
            planning: record.planning.clone(),
            corrections: record.corrections.clone(),
            planned: record.planned.clone(),
            paths: None,
        }
    }

    /// Returns the envelope `agent` holds from the allocation in force.
    pub(super) fn kept(&self, agent: AgentId) -> Option<Envelope> {
        let allocation = self.allocation.as_ref()?;
        (allocation.envelopes.iter())
            .find(|(id, _)| *id == agent)
            .map(|(_, envelope)| *envelope)
    }

    /// Returns the decision as a tool reads it, `replayed` when it came from a
    /// journal; `None` before any round.
    pub(super) fn view(&self, replayed: bool) -> Option<DecisionView> {
        let allocation = self.allocation.as_ref()?;
        Some(DecisionView {
            epoch: allocation.epoch,
            trigger: allocation.trigger,
            target: self.target,
            why: self.why.clone(),
            envelopes: allocation.envelopes.clone(),
            planned: self.planned.clone(),
            corrections: self.corrections.clone(),
            planning: self.planning.clone(),
            replayed,
        })
    }
}
