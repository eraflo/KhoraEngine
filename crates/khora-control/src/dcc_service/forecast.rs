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

//! Forecasting the frame's total cost from the per-agent cost models.

use super::COST_MODEL_CAPACITY;
use crate::cost_model::{ComplexityClass, CostModel};

use khora_core::agent::gorna::AgentId;
use std::collections::{HashMap, HashSet};

/// What each agent is learnt to cost, to forecast the frame before it runs.
#[derive(Debug, Default)]
pub(super) struct CostForecast {
    agents: HashMap<AgentId, AgentCost>,
}

impl CostForecast {
    /// Records that `agent` took `time_ms` at `workload`, the one it is forecast at next.
    pub(super) fn observe(&mut self, agent: AgentId, workload: f64, time_ms: f64) {
        let cost = self.agents.entry(agent).or_insert_with(|| AgentCost {
            model: CostModel::new(COST_MODEL_CAPACITY),
            workload,
        });
        cost.model.record(workload, time_ms);
        cost.workload = workload;
    }

    /// Forecasts the frame's cost in milliseconds: each wave's slowest member, summed over `waves`.
    ///
    /// An agent absent from `waves` is its own wave, and one of `background` runs
    /// off the frame and adds nothing. `None` until some agent's model has a fit.
    pub(super) fn frame_ms(&self, waves: &[Vec<AgentId>], background: &[AgentId]) -> Option<f64> {
        let slowest = |wave: &[AgentId]| {
            (wave.iter())
                .filter(|id| !background.contains(id))
                .filter_map(|id| self.agents.get(id)?.predict_ms())
                .reduce(f64::max)
        };
        let planned: HashSet<&AgentId> = waves.iter().flatten().collect();
        let alone = (self.agents.keys())
            .filter(|id| !planned.contains(id))
            .map(std::slice::from_ref);
        (waves.iter().map(Vec::as_slice).chain(alone))
            .filter_map(slowest)
            .reduce(|total, wave| total + wave)
    }

    /// Returns each agent's complexity class, for those whose model has a fit.
    pub(super) fn classes(&self) -> impl Iterator<Item = (AgentId, ComplexityClass)> + '_ {
        (self.agents.iter())
            .filter_map(|(id, cost)| cost.model.best_fit().map(|(class, _)| (*id, class)))
    }
}

/// One agent's cost model, and the workload it last reported.
#[derive(Debug)]
struct AgentCost {
    model: CostModel,
    workload: f64,
}

impl AgentCost {
    /// Returns the cost in milliseconds at the last workload, `None` until the model has a fit.
    fn predict_ms(&self) -> Option<f64> {
        self.model.predict_ms(self.workload).map(|ms| ms.max(0.0))
    }
}
