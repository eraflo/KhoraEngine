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

//! What the last live round read of the agents and the machine.

use khora_core::agent::gorna::protocol::Offer;
use khora_core::agent::gorna::AgentId;
use khora_core::agent::AgentImportance;
use khora_core::lane::cost::PerDevice;

/// What the last live round read; a replayed epoch leaves it.
#[derive(Debug, Default)]
pub(super) struct Heard {
    /// The offers, as the agents answered them.
    pub(super) offers: Vec<Offer>,
    /// The agents found at the background, off the frame.
    pub(super) background: Vec<AgentId>,
    /// Each agent's importance, by agent.
    pub(super) importance: Vec<(AgentId, AgentImportance)>,
    /// The bytes the agents may hold on each device; `None` where no limit is known.
    pub(super) memory: PerDevice<Option<u64>>,
}
