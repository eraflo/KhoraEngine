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

//! An agent as the registry holds it: what never changes of it, readable without its lock.

use khora_core::agent::gorna::AgentId;
use khora_core::agent::{Agent, Contention, ExecutionTiming, Place};
use khora_core::sync::LockExt;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// An agent, with its name, its timing and its family's place, read once under its lock.
///
/// The scheduler and the rounds name it by its id, even while it is busy.
pub struct HeldAgent {
    /// The agent.
    pub agent: Arc<Mutex<dyn Agent>>,
    /// Its name.
    pub id: AgentId,
    /// The timing it declares: the one the registry checked for cycles, and every order is
    /// built from.
    pub timing: ExecutionTiming,
    /// Its family's place, which runs its layer.
    pub place: Arc<Mutex<Place>>,
}

impl HeldAgent {
    /// Reads `agent` under its lock, recovering it from a panic.
    pub fn new(agent: Arc<Mutex<dyn Agent>>) -> Self {
        let (id, timing, place) = {
            let agent = agent.lock_recovered();
            (agent.id(), agent.execution_timing(), agent.place())
        };
        Self {
            agent,
            id,
            timing,
            place,
        }
    }

    /// Returns the step the agent's family runs at, read from its place; `None` for a
    /// family that runs every frame.
    ///
    /// Never zero: a place refuses a step of zero.
    pub(crate) fn fixed_step(&self) -> Option<Duration> {
        self.place.lock_recovered().fixed_step()
    }

    /// Returns what the agent competes for this frame: its installed layer's declaration.
    pub(crate) fn contention(&self) -> Contention {
        self.place.lock_recovered().contention()
    }
}
