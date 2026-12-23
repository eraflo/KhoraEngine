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

//! GORNA, the DCC's side of the protocol: one round per epoch, from each
//! agent's [`Offer`] to the envelopes it [`decide`](decide())s.
//!
//! See the book: concepts/arbiter.md, "How the DCC shares the time".

use khora_core::agent::gorna::protocol::{
    Allocation, Envelope, Epoch, Offer, OfferRequest, Trigger, Why,
};
use khora_core::agent::gorna::{
    AgentId, Correction, DecisionView, EpochRecord, Planning, StrategyId,
};
use khora_core::agent::{Agent, AgentImportance};
use khora_core::lane::cost::{Cost, PerDevice, PerLink};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod admission;
pub(crate) mod arbiter;
pub mod cost_book;
mod decide;
mod decided;
mod heard;
pub(crate) mod in_quotes;
mod known_agents;
mod plan;
pub mod planning;
mod policies;
mod round;
mod round_paths;
mod round_request;
mod share;
mod units;

use arbiter::Arbiter;
use cost_book::CostBook;
pub use decide::{decide, Bid, Round};
use decided::Decided;
use heard::Heard;
use known_agents::KnownAgents;
use planning::{Planner, PlanningConfig};
pub use policies::Policies;
use round_paths::{kept_cost, path_of, RoundPaths};
pub use round_request::RoundRequest;

const MAX_STALLED_AGENTS: usize = 2;

/// Returns the row `decision` planned for each agent it lends an envelope for.
///
/// A `Safety` round plans every offering agent's floor. An agent that keeps
/// the envelope it holds (late, or `Stable`) has no row planned.
fn planned_rows(decision: &arbiter::Decision, bids: &[Bid]) -> Vec<(AgentId, StrategyId)> {
    let floor_of = |agent: AgentId| {
        (bids.iter())
            .find(|bid| bid.offer.agent == agent && !bid.offer.rows.is_empty())
            .map(|bid| bid.offer.floor)
    };
    if decision.allocation.trigger == Trigger::Safety {
        return (decision.rows.iter())
            .filter_map(|(agent, _)| floor_of(*agent).map(|floor| (*agent, floor)))
            .collect();
    }
    (decision.rows.iter())
        .filter(|(agent, _)| !decision.kept.contains(agent))
        .copied()
        .collect()
}

fn try_lock_agent_with_timeout<T: ?Sized>(
    mutex: &Mutex<T>,
    timeout: Duration,
) -> Option<std::sync::MutexGuard<'_, T>> {
    let start = Instant::now();
    loop {
        match mutex.try_lock() {
            Ok(guard) => return Some(guard),
            Err(std::sync::TryLockError::WouldBlock) => {
                if start.elapsed() >= timeout {
                    return None;
                }
                std::thread::yield_now();
            }
            Err(std::sync::TryLockError::Poisoned(err)) => {
                log::error!("Agent mutex poisoned: {}", err);
                return None;
            }
        }
    }
}

/// The DCC's side of GORNA: the rounds, the epochs, and the allocation in
/// force.
pub struct GornaArbitrator {
    /// How long a round waits for an agent's lock, and for its offer.
    lock_timeout: Duration,
    /// The last epoch opened.
    epoch: Epoch,
    /// The proposers behind the shield.
    arbiter: Arbiter,
    /// What the DCC learns between rounds for its planning.
    planner: Planner,
    /// What the DCC learnt of each row's measured time against its quote.
    book: CostBook,
    /// The decision in force.
    decided: Decided,
    /// What the last live round read.
    heard: Heard,
    /// Each agent the rounds heard.
    known: KnownAgents,
}

impl GornaArbitrator {
    /// Creates an arbitrator that waits at most `lock_timeout` for an agent's
    /// lock and for its offer.
    pub fn new(lock_timeout: Duration) -> Self {
        Self {
            lock_timeout,
            epoch: Epoch::default(),
            arbiter: Arbiter::default(),
            planner: Planner::new(PlanningConfig::default()),
            book: CostBook::new(cost_book::CostBookConfig::default()),
            decided: Decided::default(),
            heard: Heard::default(),
            known: KnownAgents::default(),
        }
    }

    /// Returns the allocation in force, if a round ran.
    pub fn in_force(&self) -> Option<&Allocation> {
        self.decided.allocation.as_ref()
    }

    /// Returns what decided the last round, and why: the proposer, the trigger,
    /// the constraint that stopped the plan growing, the upgrades refused.
    pub fn why(&self) -> &Why {
        &self.decided.why
    }

    /// Returns the last round's offers as the agents answered them, before
    /// the cost book corrected them.
    pub fn offers(&self) -> &[Offer] {
        &self.heard.offers
    }

    /// Returns the agents the last round found at the background phase.
    ///
    /// They run off the frame, so they add nothing to its critical path.
    pub fn background(&self) -> &[AgentId] {
        &self.heard.background
    }

    /// Returns the target time for the frame the last round shared.
    pub fn target(&self) -> Duration {
        self.decided.target
    }

    /// Returns the critical path on each device of the rows the last round would
    /// have planned at the [least target](RoundRequest::least_target).
    ///
    /// The floors' when nothing else fits it. `None` when none was asked.
    pub fn least_path(&self) -> Option<PerDevice<Duration>> {
        self.decided.paths.and_then(|paths| paths.least)
    }

    /// Returns the last round's critical path on each device with the rows it
    /// planned, `None` before any round.
    pub fn planned_path(&self) -> Option<PerDevice<Duration>> {
        self.decided.paths.map(|paths| paths.planned)
    }

    /// Returns each agent's importance as the last round read it, by agent.
    pub fn importance(&self) -> &[(AgentId, AgentImportance)] {
        &self.heard.importance
    }

    /// Returns the bytes the last round let the agents hold on each device;
    /// `None` where it knew no limit.
    pub fn memory(&self) -> PerDevice<Option<u64>> {
        self.heard.memory
    }

    /// Returns what the DCC learns between rounds for its planning.
    ///
    /// The switches measured, the frames' spread, each agent's workload trend
    /// and class.
    pub(crate) fn planner_mut(&mut self) -> &mut Planner {
        &mut self.planner
    }

    /// Returns what the last round planned for beyond its frame.
    pub fn planning(&self) -> &Planning {
        &self.decided.planning
    }

    /// Returns what the DCC learnt of each (agent, row).
    pub fn cost_book(&self) -> &CostBook {
        &self.book
    }

    /// Returns, to update, what the DCC learns of each (agent, row): the
    /// correction from its quoted host time to its measured one.
    pub fn cost_book_mut(&mut self) -> &mut CostBook {
        &mut self.book
    }

    /// Returns the correction of each row the last round was offered.
    pub fn corrections(&self) -> &[(AgentId, StrategyId, Correction)] {
        &self.decided.corrections
    }

    /// Returns the row the last round planned for each agent.
    pub fn planned(&self) -> &[(AgentId, StrategyId)] {
        &self.decided.planned
    }

    /// Returns the decision in force as a tool reads it, `replayed` when it
    /// came from a journal; `None` before any round.
    pub fn view(&self, replayed: bool) -> Option<DecisionView> {
        self.decided.view(replayed)
    }

    /// Runs the round `request` asks and returns the allocation it decides.
    ///
    /// The allocation stays in force until the next round; the scheduler, not
    /// the round, lends it at a frame start. The round is `Trigger::Safety`
    /// instead of the trigger asked when the report detects a death spiral, too
    /// many agents are stalled, or the floors do not fit.
    ///
    /// See the book: concepts/arbiter.md, "How the DCC shares the time".
    pub fn allocate(&mut self, request: &RoundRequest<'_>) -> Allocation {
        let &RoundRequest {
            context,
            report,
            trigger,
            agents,
            waves,
            least_target,
            ..
        } = request;
        self.epoch = Epoch(self.epoch.0 + 1);
        let epoch = self.epoch;
        let target_ms = f64::from(report.suggested_latency_ms * context.global_budget_multiplier);
        let target = Duration::from_secs_f64(target_ms.max(0.0) / 1_000.0);
        let stalled = self.stalled(agents);
        let trigger = if report.death_spiral_detected || stalled >= MAX_STALLED_AGENTS {
            log::error!(
                "GORNA: death spiral ({stalled} stalled agents): every agent is lent its floor"
            );
            Trigger::Safety
        } else {
            trigger
        };

        let (mut bids, heard) = self.ask(request, target);
        // What the round plans for beyond its frame, from the offers as the
        // agents answered them: which row each one runs.
        let planning = self.planner.planning(&heard.offers, epoch);
        // Each row is planned at the time it is measured to take, not the
        // time it quotes: the round decides in measured time.
        let mut corrections = self.book.corrections(&heard.offers);
        // A busy agent offered nothing: its kept envelope is corrected by the
        // row it last said it runs.
        for bid in bids.iter().filter(|bid| bid.offer.rows.is_empty()) {
            let (agent, row) = (bid.offer.agent, bid.offer.current);
            corrections.push((agent, row, self.book.correction(agent, row)));
        }
        // The envelopes kept, as the agents hold them, in their quoted units.
        let held: Vec<(AgentId, Envelope)> = (bids.iter())
            .filter_map(|bid| bid.kept.map(|kept| (bid.offer.agent, kept)))
            .collect();
        for bid in &mut bids {
            cost_book::correct_bid(bid, &corrections, planning.caution);
        }
        let round = Round {
            epoch,
            trigger,
            target,
            memory: heard.memory,
            link_rate: PerLink::default(),
            waves,
            background: &heard.background,
            bids: &bids,
            planning: planning.clone(),
        };
        let mut decision = self.arbiter.decide(&round);
        let planned = planned_rows(&decision, &bids);
        // An agent that offered nothing counts for nothing among the rows
        // planned, and for its whole envelope in the least path: what a frame
        // takes beyond the agents is then read too long, never too short.
        let least = least_target.map(|target| {
            let round = Round {
                trigger: Trigger::Refresh,
                target,
                ..round.clone()
            };
            let planned = planned_rows(&self.arbiter.decide(&round), &bids);
            path_of(&round, &heard.offers, &corrections, &planned, kept_cost)
        });
        let paths = RoundPaths {
            least,
            planned: path_of(&round, &heard.offers, &corrections, &planned, |_| {
                Cost::default()
            }),
        };
        // Each agent chooses its row by its own quotes: the envelopes are lent
        // in those units, and held to the plan at them.
        in_quotes::lend_in_quotes(
            &mut decision.allocation,
            &in_quotes::Lending {
                quoted: &heard.offers,
                bids: &bids,
                planned: &decision.rows,
                kept: &decision.kept,
                held: &held,
                corrections: &corrections,
                caution: planning.caution,
            },
        );
        self.heard = heard;
        self.decided = Decided {
            allocation: Some(decision.allocation.clone()),
            target,
            why: decision.why,
            planning,
            corrections,
            planned,
            paths: Some(paths),
        };
        decision.allocation
    }

    /// Puts a recorded epoch in force, with its reasons, without asking for
    /// offers: a replay.
    ///
    /// The next live round keeps from it the envelopes of the agents that
    /// answer late.
    pub fn reissue(&mut self, record: &EpochRecord) {
        self.epoch = self.epoch.max(record.allocation.epoch);
        self.decided = Decided::reissued(record);
    }

    /// Asks every agent of `request` for its offer at `target`; returns their
    /// bids and what was read of them.
    ///
    /// An agent busy through the whole deadline is like a late one: it keeps
    /// the envelope it holds, which it runs on still. One never heard before
    /// makes no bid.
    fn ask(&mut self, request: &RoundRequest<'_>, target: Duration) -> (Vec<Bid>, Heard) {
        let policies = request.policies;
        let mut bids = Vec::with_capacity(request.agents.len());
        let hardware = &request.context.hardware;
        let mut heard = Heard {
            memory: PerDevice {
                gpu: hardware.available_vram.or(hardware.total_vram),
                ..PerDevice::default()
            },
            ..Heard::default()
        };
        self.known.forget_gone();
        for lock in request.agents {
            let Some(mut agent) = try_lock_agent_with_timeout(lock, self.lock_timeout) else {
                let Some((id, current)) = self.known.find(lock) else {
                    continue;
                };
                log::warn!("GORNA: agent {id} was busy through the round; it keeps its envelope");
                if let Some(kept) = self.decided.kept(id) {
                    bids.push(Bid {
                        offer: Offer {
                            agent: id,
                            epoch: self.epoch,
                            rows: Vec::new(),
                            floor: StrategyId::LowPower,
                            current,
                            health: 1.0,
                        },
                        importance: AgentImportance::Optional,
                        mode: policies.mode(id),
                        hints: policies.hints(id),
                        kept: Some(kept),
                        late: true,
                    });
                }
                continue;
            };
            let asked = OfferRequest {
                epoch: self.epoch,
                target,
                reply_by: Instant::now() + self.lock_timeout,
            };
            let offer = agent.offer(&asked);
            let late = Instant::now() > asked.reply_by;
            let timing = agent.execution_timing();
            let id = agent.id();
            drop(agent);
            self.known.heard(lock, id, offer.current);
            if timing.phase == khora_core::agent::ExecutionPhase::BACKGROUND {
                heard.background.push(id);
            }
            heard.offers.push(offer.clone());
            bids.push(Bid {
                kept: self.decided.kept(id),
                late,
                importance: timing.importance,
                mode: policies.mode(id),
                hints: policies.hints(id),
                offer,
            });
        }
        heard.importance = (bids.iter())
            .map(|bid| (bid.offer.agent, bid.importance))
            .collect();
        heard.importance.sort_by_key(|(agent, _)| *agent);
        (bids, heard)
    }

    /// Counts how many of `agents` report they are stalled.
    fn stalled(&self, agents: &[Arc<Mutex<dyn Agent>>]) -> usize {
        agents
            .iter()
            .filter_map(|agent| try_lock_agent_with_timeout(agent, self.lock_timeout))
            .filter(|agent| {
                let report = agent.report();
                if report.stalled {
                    log::warn!(
                        "GORNA: agent {} is stalled. Health={:.2}: {}",
                        report.agent,
                        report.health,
                        report.message.as_deref().unwrap_or("")
                    );
                }
                report.stalled
            })
            .count()
    }
}

#[cfg(test)]
mod tests;
