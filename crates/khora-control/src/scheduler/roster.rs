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

//! The frame's roster: the agents of the families on, and the order each phase
//! runs them in, kept from frame to frame until what decides them changes.

use super::clocks::FrameClocks;
use super::AgentSelection;
use crate::agent_registry::AgentRegistry;
use crate::held_agent::HeldAgent;
use khora_core::agent::dependency::DependencyKind;
use khora_core::agent::gorna::AgentId;
use khora_core::agent::ExecutionPhase;
use khora_core::graph::topological_sort;
use khora_core::sync::LockExt;
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

/// The agents of the families on, and the order each phase runs them in.
///
/// An agent's timing is the one it registered with, so only the registry, the families
/// off and the places' fixed steps move the order.
#[derive(Default)]
pub(super) struct Roster {
    /// Every agent of a family on, in the registry's order.
    agents: Arc<Vec<Arc<HeldAgent>>>,
    /// The registry's generation and the families off the roster was built for.
    built_for: Option<(u64, BTreeSet<AgentId>)>,
    /// Per agent of `agents`, whether its place ran at a fixed step when last read.
    fixed: Option<Vec<bool>>,
    /// Each phase's order, built on first use.
    phases: HashMap<ExecutionPhase, PhaseOrder>,
}

impl Roster {
    /// Brings the roster up to `registry` and the families off in `inactive`.
    pub(super) fn refresh(
        &mut self,
        registry: &Mutex<AgentRegistry>,
        inactive: &BTreeSet<AgentId>,
    ) {
        let registry = registry.lock_recovered();
        let generation = registry.generation();
        let current = (self.built_for.as_ref())
            .is_some_and(|(built, off)| *built == generation && off == inactive);
        if current {
            return;
        }
        self.built_for = Some((generation, inactive.clone()));
        self.agents = Arc::new(registry.active(inactive).cloned().collect());
        self.fixed = None;
        self.phases.clear();
    }

    /// Reads again whether each agent's place runs at a fixed step, forgetting the orders
    /// when one changed.
    pub(super) fn refresh_fixed(&mut self) {
        let fixed: Vec<bool> = (self.agents.iter())
            .map(|held| held.fixed_step().is_some())
            .collect();
        if self.fixed.as_ref() != Some(&fixed) {
            self.fixed = Some(fixed);
            self.phases.clear();
        }
    }

    /// Returns every agent of a family on, in the registry's order.
    pub(super) fn agents(&self) -> &Arc<Vec<Arc<HeldAgent>>> {
        &self.agents
    }

    /// Builds `phase`'s order, unless it is built already.
    pub(super) fn prepare(&mut self, phase: ExecutionPhase) {
        if self.fixed.is_none() {
            self.refresh_fixed();
        }
        if self.phases.contains_key(&phase) {
            return;
        }
        let members = self.members(phase, |_| true);
        let fixed = self.members(phase, |i| self.is_fixed(i));
        let once = sort_agents(&self.agents, self.members(phase, |i| !self.is_fixed(i)));
        // Sorted from the roster's order, as each subset is: one subset's order is
        // not the other's restricted.
        let all = if fixed.is_empty() {
            once.clone()
        } else {
            sort_agents(&self.agents, members)
        };
        let fixed = sort_agents(&self.agents, fixed);
        self.phases.insert(phase, PhaseOrder { all, fixed, once });
    }

    /// Returns the agents of `phase` that `selection` runs, in their order.
    ///
    /// A fixed round runs the fixed agents still owed more than `round` sub-steps by
    /// `clocks`. Call [`prepare`](Self::prepare) first: an unprepared phase runs none.
    pub(super) fn order(
        &self,
        phase: ExecutionPhase,
        selection: AgentSelection,
        clocks: &FrameClocks,
    ) -> Cow<'_, [usize]> {
        let Some(order) = self.phases.get(&phase) else {
            return Cow::Borrowed(&[]);
        };
        match selection {
            AgentSelection::All => Cow::Borrowed(&order.all),
            AgentSelection::ExcludeFixed => Cow::Borrowed(&order.once),
            AgentSelection::FixedRound(round) => {
                let owed = |i: usize| clocks.owes(self.agents[i].id, round);
                if order.fixed.iter().all(|&i| owed(i)) {
                    Cow::Borrowed(&order.fixed)
                } else {
                    let owing = self.members(phase, |i| self.is_fixed(i) && owed(i));
                    Cow::Owned(sort_agents(&self.agents, owing))
                }
            }
        }
    }

    /// Returns `phase`'s fixed agents and its others, each in its order.
    ///
    /// Call [`prepare`](Self::prepare) first: an unprepared phase has none.
    pub(super) fn split(&self, phase: ExecutionPhase) -> (&[usize], &[usize]) {
        self.phases
            .get(&phase)
            .map_or((&[], &[]), |order| (&order.fixed, &order.once))
    }

    /// Returns the agents of `phase` that `keep` keeps, in the roster's order.
    fn members(&self, phase: ExecutionPhase, keep: impl Fn(usize) -> bool) -> Vec<usize> {
        (0..self.agents.len())
            .filter(|&i| self.agents[i].timing.phase == phase && keep(i))
            .collect()
    }

    fn is_fixed(&self, i: usize) -> bool {
        self.fixed.as_ref().is_some_and(|fixed| fixed[i])
    }
}

/// A phase's agents in the order they run, as indices into the roster.
struct PhaseOrder {
    /// All of them.
    all: Vec<usize>,
    /// The ones whose place runs at a fixed step.
    fixed: Vec<usize>,
    /// The others.
    once: Vec<usize>,
}

/// Orders a phase's agents by their Hard dependencies, then by importance and priority.
///
/// `agents` and the result are indices into `held`.
fn sort_agents(held: &[Arc<HeldAgent>], mut agents: Vec<usize>) -> Vec<usize> {
    agents.sort_by(|&a, &b| {
        let (a, b) = (&held[a].timing, &held[b].timing);
        let imp_ord = a.importance.cmp(&b.importance);
        if imp_ord != std::cmp::Ordering::Equal {
            return imp_ord;
        }
        b.priority
            .partial_cmp(&a.priority)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // Build (id -> index) map after the importance sort so the topo result
    // can be reassembled cheaply.
    let id_to_index: std::collections::HashMap<AgentId, usize> = agents
        .iter()
        .enumerate()
        .map(|(idx, &agent)| (held[agent].id, idx))
        .collect();

    // In the importance + priority order: the topological sort keeps its
    // input order among agents no dependency orders.
    let mut nodes: Vec<(usize, AgentId)> = id_to_index.iter().map(|(id, i)| (*i, *id)).collect();
    nodes.sort_unstable_by_key(|(index, _)| *index);
    let nodes: Vec<AgentId> = nodes.into_iter().map(|(_, id)| id).collect();

    // Build hard-dep edges (parent = dep target, child = dependent agent)
    // — the dep target must run first.
    let mut edges: Vec<(AgentId, AgentId)> = Vec::new();
    for &agent in &agents {
        let agent_id = held[agent].id;
        for dep in &held[agent].timing.dependencies {
            if matches!(dep.kind, DependencyKind::Hard) && id_to_index.contains_key(&dep.target) {
                edges.push((dep.target, agent_id));
            }
        }
    }

    // The registry refuses an agent that closes a cycle of Hard dependencies,
    // and a phase's edges come from the timings it read when it checked them:
    // the sort always succeeds.
    let order = topological_sort(nodes, edges).unwrap_or_else(|_| {
        unreachable!("the agent registry refuses a cycle of Hard dependencies")
    });
    // Reassemble agents in topo order. Equal-priority nodes inherit
    // the importance+priority ordering already applied above.
    let mut taken: Vec<Option<usize>> = agents.into_iter().map(Some).collect();
    order
        .into_iter()
        .filter_map(|id| {
            id_to_index
                .get(&id)
                .copied()
                .and_then(|idx| taken[idx].take())
        })
        .collect()
}
