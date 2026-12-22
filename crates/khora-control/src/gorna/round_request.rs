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

//! What a round is asked.

use super::Policies;
use crate::analysis::AnalysisReport;
use crate::dcc_context::DccContext;
use khora_core::agent::gorna::protocol::Trigger;
use khora_core::agent::gorna::AgentId;
use khora_core::agent::Agent;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// All a round reads beyond what the arbitrator learnt between rounds.
///
/// Nothing of it stays from one round to the next.
#[derive(Clone, Copy)]
pub struct RoundRequest<'a> {
    /// The machine and the budget multiplier the round shares under.
    pub context: &'a DccContext,
    /// The analysis that gives the frame's target time.
    pub report: &'a AnalysisReport,
    /// What opens the round.
    pub trigger: Trigger,
    /// The agents asked for an offer.
    pub agents: &'a [Arc<Mutex<dyn Agent>>],
    /// The developer's modes and hints.
    pub policies: &'a Policies,
    /// The agents run side by side, by wave: a wave costs its slowest member.
    ///
    /// Empty means serial execution.
    pub waves: &'a [Vec<AgentId>],
    /// The target the round is also planned at, for its least path alone.
    ///
    /// It changes nothing of what is lent.
    pub least_target: Option<Duration>,
}
