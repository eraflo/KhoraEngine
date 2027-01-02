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

//! What a round decided for an epoch, with its reasons.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::protocol::{Allocation, Why};
use super::{AgentId, Correction, Planning, StrategyId};

/// What a round decided for an epoch: what is lent, and what it was decided from.
///
/// The default is no decision: nothing lent, nothing planned.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EpochDecision {
    /// What the round lends, in the agents' quoted units.
    pub allocation: Allocation,
    /// The frame's target time the round shared.
    pub target: Duration,
    /// What decided it, the constraint that bound it, the upgrades it refused.
    pub why: Why,
    /// What the round planned for beyond its frame: the switch charges, the
    /// margin and each agent's growth.
    pub planning: Planning,
    /// The correction of each row the round was offered, by agent and row:
    /// what its quoted host time was planned at.
    pub corrections: Vec<(AgentId, StrategyId, Correction)>,
    /// The row the round planned for each agent.
    pub planned: Vec<(AgentId, StrategyId)>,
}
