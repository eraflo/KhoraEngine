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

//! The agents the rounds have heard, named by their lock.

use khora_core::agent::gorna::{AgentId, StrategyId};
use khora_core::agent::Agent;
use std::sync::{Arc, Mutex, Weak};

/// Each agent heard, by its lock: names one busy through a round without locking it.
#[derive(Default)]
pub(super) struct KnownAgents {
    /// One entry per lock.
    pub(super) agents: Vec<Known>,
}

impl KnownAgents {
    /// Forgets the agents nobody holds any more.
    pub(super) fn forget_gone(&mut self) {
        self.agents.retain(|known| known.lock.strong_count() > 0);
    }

    /// Records that the agent behind `lock` is `id` and `runs` that row, in place of what it said before.
    pub(super) fn heard(&mut self, lock: &Arc<Mutex<dyn Agent>>, id: AgentId, runs: StrategyId) {
        let lock = Arc::downgrade(lock);
        match (self.agents.iter_mut()).find(|known| known.lock.ptr_eq(&lock)) {
            Some(known) => (known.id, known.runs) = (id, runs),
            None => self.agents.push(Known { lock, id, runs }),
        }
    }

    /// Returns the id and the row last heard of the agent behind `lock`, if any.
    pub(super) fn find(&self, lock: &Arc<Mutex<dyn Agent>>) -> Option<(AgentId, StrategyId)> {
        let lock = Arc::downgrade(lock);
        (self.agents.iter())
            .find(|known| known.lock.ptr_eq(&lock))
            .map(|known| (known.id, known.runs))
    }
}

/// An agent heard, by a weak reference to its lock.
///
/// The weak reference keeps a removed agent's lock address from being reused.
pub(super) struct Known {
    lock: Weak<Mutex<dyn Agent>>,
    id: AgentId,
    runs: StrategyId,
}
