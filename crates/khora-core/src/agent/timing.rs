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

//! Execution timing declarations for agents.

use super::dependency::AgentDependency;
use super::execution_phase::ExecutionPhase;

/// When an agent's family runs in the frame, and how much it matters.
///
/// Whether it runs at all is its family's state in force
/// ([`Activation`](crate::agent::Activation)), not this struct's.
#[derive(Debug, Clone)]
pub struct ExecutionTiming {
    /// The phase the agent runs in, once a frame: its place's.
    pub phase: ExecutionPhase,
    /// Priority within the phase (higher = executed earlier).
    pub priority: f32,
    /// Importance for budget management.
    pub importance: AgentImportance,
    /// Dependencies on other agents.
    pub dependencies: Vec<AgentDependency>,
}

impl Default for ExecutionTiming {
    fn default() -> Self {
        Self {
            phase: ExecutionPhase::OUTPUT,
            priority: 0.5,
            importance: AgentImportance::Important,
            dependencies: Vec::new(),
        }
    }
}

/// How critical an agent is to the frame: what its quality weighs when the DCC shares the time.
///
/// No agent is skipped to save frame time: under pressure each runs a cheaper
/// row, down to its floor, and the least important give way first.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum AgentImportance {
    /// The frame is wrong without it.
    Critical,
    /// The frame is poorer without it.
    Important,
    /// Nice to have: the first to give way.
    Optional,
}

#[cfg(test)]
mod tests {
    use super::{ExecutionPhase, ExecutionTiming};

    /// **An agent runs in one phase, `OUTPUT` unless it says otherwise.**
    #[test]
    fn the_default_timing_runs_in_output() {
        assert_eq!(ExecutionTiming::default().phase, ExecutionPhase::OUTPUT);
    }
}
