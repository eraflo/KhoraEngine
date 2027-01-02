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

//! The decision journal: each epoch's inputs, its allocation and its reasons.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::protocol::{Envelope, Offer, Report};
use super::{AdaptationMode, AgentHints, AgentId, EpochDecision};
use crate::agent::AgentImportance;
use crate::lane::cost::PerDevice;

/// An ordered, replayable recording of GORNA's decisions: for each epoch,
/// what the round was given and what it decided.
///
/// A round is a pure function of its inputs (no RNG), so lending the recorded
/// allocations again reproduces a session's adaptation — for QA, network
/// lockstep and bug reproduction. Recorded by the DCC while recording is
/// enabled; replayed one allocation a tick, through the scheduler's channel,
/// asking agents for no offer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DecisionTrace {
    /// Each epoch, in the order the DCC opened them.
    pub epochs: Vec<EpochRecord>,
}

/// One epoch of a [`DecisionTrace`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EpochRecord {
    /// What the round decided.
    pub decision: EpochDecision,
    /// Each agent's offer, as it answered.
    pub offers: Vec<Offer>,
    /// Each agent's latest report when the round opened.
    pub reports: Vec<Report>,
    /// The scheduler's waves: the agents of one wave run side by side.
    pub waves: Vec<Vec<AgentId>>,
    /// The developer's adaptation mode for each agent that set one.
    pub policies: Vec<(AgentId, AdaptationMode)>,
    /// The developer's hints for each agent that has some.
    pub hints: Vec<(AgentId, AgentHints)>,
    /// Why the round opened, in words: the analysis' alerts.
    pub reasons: Vec<String>,
    /// Each agent's importance, in the agents' order.
    pub importance: Vec<(AgentId, AgentImportance)>,
    /// The bytes the agents could hold on each device, as the round read
    /// them; `None` where it was not known.
    pub memory: PerDevice<Option<u64>>,
    /// The agents that ran off the frame, at the background.
    pub background: Vec<AgentId>,
    /// When the epoch opened, since recording started.
    pub at: Duration,
    /// How the frames ran since the previous epoch.
    pub frames: FrameSummary,
    /// The envelopes in force when the round opened, by agent: what a
    /// `Stable` agent keeps, and what a late or busy one runs on still.
    pub in_force: Vec<(AgentId, Envelope)>,
}

/// How a run of frames went: their critical paths, summed up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct FrameSummary {
    /// How many frames ran.
    pub count: u32,
    /// How many of them lasted longer than their target.
    pub over_target: u32,
    /// The longest of them.
    pub worst: Duration,
    /// Their mean.
    pub mean: Duration,
}
