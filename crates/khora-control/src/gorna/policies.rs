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

//! The developer's rules of the round: each agent's adaptation mode and hints.

use khora_core::agent::gorna::{AdaptationMode, AgentHints, AgentId, EngineHint};
use std::collections::HashMap;

/// A rule of each agent that has one, in the agents' order.
type Listed<T> = Vec<(AgentId, T)>;

/// The adaptation mode and the hints the developer gave each agent.
///
/// An agent given none runs the default ones.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Policies {
    modes: HashMap<AgentId, AdaptationMode>,
    hints: HashMap<AgentId, AgentHints>,
}

impl Policies {
    /// Returns `agent`'s mode, the default one when it was given none.
    pub fn mode(&self, agent: AgentId) -> AdaptationMode {
        self.modes.get(&agent).copied().unwrap_or_default()
    }

    /// Returns `agent`'s hints, the default ones when it was given none.
    pub fn hints(&self, agent: AgentId) -> AgentHints {
        self.hints.get(&agent).copied().unwrap_or_default()
    }

    /// Sets `agent`'s mode.
    pub fn set_mode(&mut self, agent: AgentId, mode: AdaptationMode) {
        self.modes.insert(agent, mode);
    }

    /// Adds `hint` to those of its agent, the latest of each kind winning.
    pub fn hint(&mut self, hint: EngineHint) {
        self.hints.entry(hint.agent()).or_default().apply(hint);
    }

    /// Removes every hint of `agent`.
    pub fn clear_hints(&mut self, agent: AgentId) {
        self.hints.remove(&agent);
    }

    /// Returns the hints of each agent that has some.
    pub fn all_hints(&self) -> &HashMap<AgentId, AgentHints> {
        &self.hints
    }

    /// Returns these policies without the rules set to their default.
    ///
    /// Two policies give every agent the same rules when these are equal.
    pub fn effective(&self) -> Self {
        Self {
            modes: effective(&self.modes),
            hints: effective(&self.hints),
        }
    }

    /// Returns each mode set, then the hints of each agent that has some, both in
    /// the agents' order.
    pub fn by_agent(&self) -> (Listed<AdaptationMode>, Listed<AgentHints>) {
        (by_agent(&self.modes), by_agent(&self.hints))
    }
}

/// Returns the entries of `rules` other than the default one.
fn effective<T: Copy + Default + PartialEq>(rules: &HashMap<AgentId, T>) -> HashMap<AgentId, T> {
    (rules.iter())
        .filter(|(_, rule)| **rule != T::default())
        .map(|(agent, rule)| (*agent, *rule))
        .collect()
}

/// Returns `rules` in the agents' order, so a journal reads the same from one run to the next.
fn by_agent<T: Copy>(rules: &HashMap<AgentId, T>) -> Listed<T> {
    let mut listed: Listed<T> = (rules.iter())
        .map(|(agent, rule)| (*agent, *rule))
        .collect();
    listed.sort_by_key(|(agent, _)| *agent);
    listed
}
