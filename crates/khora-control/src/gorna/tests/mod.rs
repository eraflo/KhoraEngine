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

//! The tests of GORNA as a protocol, one module per concern, around a fake
//! agent, [`Bidder`], that speaks it (`offer`, `apply`, `report`). What the
//! arbitrator keeps between rounds is in `decision.rs`.

mod allocate;
mod arbiter;
mod cost_book;
mod decide;
mod decision;
mod exact;
mod importance;
mod planning;
mod policies;
mod round_paths;
mod stalls;
mod unpriced;

use super::*;
use crate::analysis::AnalysisReport;
use crate::dcc_context::DccContext;
use crate::gorna::arbiter::problem::{grown, Problem};
use crate::gorna::arbiter::{Exact, Proposal, Proposer, Refusal, Shield};
use crate::gorna::decide::Plan;
use khora_core::agent::gorna::protocol::{
    CostBasis, Envelope, Epoch, Offer, OfferRequest, OfferRow, Report, Trigger,
};
use khora_core::agent::gorna::{AdaptationMode, AgentHints, EngineHint, StrategyId};
use khora_core::agent::{Agent, AgentImportance, ExecutionPhase, ExecutionTiming, Place};
use khora_core::lane::cost::{Cost, PerDevice};
use std::time::Instant;

/// A mebibyte.
const MIB: u64 = 1024 * 1024;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn us(n: u64) -> Duration {
    Duration::from_micros(n)
}

/// A cost of `cpu_us` on the host and nothing else.
fn cpu_cost(cpu_us: u64) -> Cost {
    Cost {
        time: PerDevice {
            cpu: us(cpu_us),
            ..PerDevice::default()
        },
        ..Cost::default()
    }
}

/// A quoted row costing `cpu_us` on the host, of `quality`.
fn row(id: StrategyId, cpu_us: u64, quality: f32) -> OfferRow {
    OfferRow {
        id,
        cost: cpu_cost(cpu_us),
        quality,
        confidence: CostBasis::Quoted,
    }
}

/// `row`, also holding `gpu_bytes` on the graphics processor.
fn row_holding(id: StrategyId, cpu_us: u64, gpu_bytes: u64, quality: f32) -> OfferRow {
    let mut row = row(id, cpu_us, quality);
    row.cost.memory.gpu = gpu_bytes;
    row
}

/// The offer of `name`, its rows and its floor, running its floor.
fn offer(name: &'static str, rows: Vec<OfferRow>, floor: StrategyId) -> Offer {
    Offer {
        agent: AgentId::new(name),
        epoch: Epoch(1),
        rows,
        floor,
        current: floor,
        health: 1.0,
    }
}

/// The envelope a row's cost asks for: its time and its memory.
fn envelope_of(cost: &Cost) -> Envelope {
    Envelope {
        time: cost.time,
        memory: cost.memory,
    }
}

/// An envelope of `cpu_us` on the host, nothing elsewhere.
fn cpu_envelope(cpu_us: u64) -> Envelope {
    Envelope {
        time: PerDevice {
            cpu: us(cpu_us),
            ..PerDevice::default()
        },
        ..Envelope::default()
    }
}

/// The envelope `allocation` lends `name`; panics when it lends none.
fn lent_to(allocation: &Allocation, name: &'static str) -> Envelope {
    allocation
        .envelopes
        .iter()
        .find(|(agent, _)| *agent == AgentId::new(name))
        .map(|(_, envelope)| *envelope)
        .unwrap_or_else(|| panic!("no envelope for `{name}` in {allocation:?}"))
}

/// The time an envelope gives on its busiest device.
fn busiest(envelope: &Envelope) -> Duration {
    let time = &envelope.time;
    time.cpu.max(time.gpu).max(time.npu).max(time.other)
}

/// Whether `cost` fits `envelope` on every device, time and memory.
fn fits(cost: &Cost, envelope: &Envelope) -> bool {
    let (t, e) = (&cost.time, &envelope.time);
    let (m, n) = (&cost.memory, &envelope.memory);
    t.cpu <= e.cpu
        && t.gpu <= e.gpu
        && t.npu <= e.npu
        && t.other <= e.other
        && m.cpu <= n.cpu
        && m.gpu <= n.gpu
        && m.npu <= n.npu
        && m.other <= n.other
}

/// Shares one agent between the test, which reads it, and the arbitrator.
fn shared<A: Agent + 'static>(agent: A) -> (Arc<Mutex<A>>, Arc<HeldAgent>) {
    let typed = Arc::new(Mutex::new(agent));
    let held = Arc::new(HeldAgent::new(typed.clone()));
    (typed, held)
}

/// What `read` says of the problem `round` plans for `bids`, admitted at `base`.
fn posed<T>(
    round: &Round<'_>,
    bids: &[&Bid],
    base: &[Plan],
    read: impl FnOnce(&Problem<'_>) -> T,
) -> T {
    let grown = grown(round, bids, base);
    read(&Problem::of(round, &grown, base))
}

/// What the shield says of `proposal` for that problem.
fn checked(
    round: &Round<'_>,
    bids: &[&Bid],
    base: &[Plan],
    proposal: &Proposal,
) -> Result<(), Refusal> {
    posed(round, bids, base, |problem| {
        Shield::check(problem, proposal)
    })
}

/// What `proposer` plans for that problem.
fn proposed(proposer: &impl Proposer, round: &Round<'_>, bids: &[&Bid], base: &[Plan]) -> Proposal {
    posed(round, bids, base, |problem| proposer.propose(problem))
}

/// What `exact` finds for that problem, and the nodes it visits.
fn searched(exact: &Exact, round: &Round<'_>, bids: &[&Bid], base: &[Plan]) -> (Proposal, u32) {
    posed(round, bids, base, |problem| exact.search(problem))
}

/// What `arbitrator`'s last round decided.
fn decided(arbitrator: &GornaArbitrator) -> &EpochDecision {
    arbitrator.decision().expect("a round ran")
}

/// A frame of `latency_ms` and nothing to report.
fn frame_of(latency_ms: f32) -> AnalysisReport {
    AnalysisReport {
        needs_negotiation: true,
        suggested_latency_ms: latency_ms,
        death_spiral_detected: false,
        alerts: Vec::new(),
    }
}

/// Playing, at the full budget, on a machine that says nothing of its memory.
fn playing() -> DccContext {
    DccContext {
        global_budget_multiplier: 1.0,
        ..Default::default()
    }
}

fn arbitrator() -> GornaArbitrator {
    GornaArbitrator::new(Duration::from_millis(100))
}

/// `name` running under `mode`, every other agent under the defaults.
fn under_mode(name: &'static str, mode: AdaptationMode) -> Policies {
    let mut policies = Policies::default();
    policies.set_mode(AgentId::new(name), mode);
    policies
}

/// `name` capped at `max_ms`, every other agent under the defaults.
fn capped(name: &'static str, max_ms: f32) -> Policies {
    let mut policies = Policies::default();
    policies.hint(EngineHint::Cap {
        agent: AgentId::new(name),
        max_ms,
    });
    policies
}

/// What a test asks of a round, for the [`RoundRequest`] to borrow.
struct Ask {
    context: DccContext,
    report: AnalysisReport,
    trigger: Trigger,
    policies: Policies,
    waves: Vec<Vec<AgentId>>,
    least_target: Option<Duration>,
}

impl Ask {
    /// A round opened by `trigger` for a frame of `latency_ms`, [`playing`]: the
    /// default policies, serial, no least path.
    fn of(latency_ms: f32, trigger: Trigger) -> Self {
        Self {
            context: playing(),
            report: frame_of(latency_ms),
            trigger,
            policies: Policies::default(),
            waves: Vec::new(),
            least_target: None,
        }
    }

    /// The same round under `policies`.
    fn under(self, policies: Policies) -> Self {
        Self { policies, ..self }
    }

    /// Runs the round over `agents`.
    fn run(&self, arbitrator: &mut GornaArbitrator, agents: &[Arc<HeldAgent>]) -> Allocation {
        arbitrator.allocate(&RoundRequest {
            context: &self.context,
            report: &self.report,
            trigger: self.trigger,
            agents,
            policies: &self.policies,
            waves: &self.waves,
            least_target: self.least_target,
        })
    }
}

/// How many runs [`teach`] reports.
const TAUGHT_RUNS: usize = 60;

/// A report of `name`'s run of `row`: its workload the host time the row
/// quoted, `quoted_us` µs; its host time measured `factor` times that.
fn run_quoting(name: &'static str, row: StrategyId, quoted_us: u64, factor: f64) -> Report {
    Report {
        agent: AgentId::new(name),
        epoch: Epoch(0),
        row,
        measured: PerDevice {
            cpu: Duration::from_secs_f64(quoted_us as f64 * factor / 1e6),
            ..PerDevice::default()
        },
        done: 1.0,
        health: 1.0,
        over_budget: false,
        stalled: false,
        workload: Some(quoted_us as f64),
        switch: None,
        message: None,
    }
}

/// Teaches `arbitrator`'s cost book that `name`'s `row`, quoting `quoted_us`
/// µs on the host, runs `factor` times its quote.
///
/// It is fed [`TAUGHT_RUNS`] reports, as the DCC feeds them.
fn teach(
    arbitrator: &mut GornaArbitrator,
    name: &'static str,
    row: StrategyId,
    quoted_us: u64,
    factor: f64,
) {
    let report = run_quoting(name, row, quoted_us, factor);
    for _ in 0..TAUGHT_RUNS {
        arbitrator.cost_book_mut().observe_report(&report);
    }
}

/// Lends each of `agents` its envelope, pin and allowed rows from
/// `allocation`, as the scheduler does at a frame start.
///
/// A round decides and lends nothing itself; the tests of what an agent makes
/// of its envelope lend it here.
fn lend(allocation: &Allocation, agents: &[Arc<HeldAgent>]) {
    for agent in agents {
        let mut agent = agent.agent.lock().expect("the agent lock");
        let id = agent.id();
        let Some((_, envelope)) = allocation.envelopes.iter().find(|(named, _)| *named == id)
        else {
            continue;
        };
        let pin = allocation
            .pins
            .iter()
            .find(|(named, _)| *named == id)
            .map(|(_, row)| *row);
        let allowed = allocation
            .allowed
            .iter()
            .find(|(named, _)| *named == id)
            .map(|(_, rows)| rows.as_slice());
        agent.apply(allocation.epoch, Some(envelope), pin, allowed);
    }
}

// ── A fake that speaks the protocol ───────────────────────────────

/// What an agent was lent by one `apply`.
#[derive(Debug, Clone, PartialEq)]
struct Lent {
    epoch: Epoch,
    envelope: Envelope,
    pin: Option<StrategyId>,
    allowed: Option<Vec<StrategyId>>,
}

/// An agent that answers `offer`, `apply` and `report` itself, and records
/// what the DCC asked and lent it.
struct Bidder {
    id: AgentId,
    importance: AgentImportance,
    phase: ExecutionPhase,
    rows: Vec<OfferRow>,
    floor: StrategyId,
    health: f32,
    stalled: bool,
    /// Whether it answers after the request's `reply_by`.
    late: bool,
    asked: Vec<OfferRequest>,
    lent: Vec<Lent>,
    place: Arc<Mutex<Place>>,
}

impl Bidder {
    /// `name`, offering `rows` with `floor` as its floor.
    fn new(name: &'static str, rows: Vec<OfferRow>, floor: StrategyId) -> Self {
        Self {
            id: AgentId::new(name),
            importance: AgentImportance::Important,
            phase: ExecutionPhase::OUTPUT,
            rows,
            floor,
            health: 1.0,
            stalled: false,
            late: false,
            asked: Vec::new(),
            lent: Vec::new(),
            place: Arc::new(Mutex::new(Place::new(AgentId::new(name)))),
        }
    }

    /// `name`, offering one `LowPower` row of `cpu_us`.
    fn single(name: &'static str, cpu_us: u64) -> Self {
        Self::new(
            name,
            vec![row(StrategyId::LowPower, cpu_us, 0.4)],
            StrategyId::LowPower,
        )
    }

    fn weighing(mut self, importance: AgentImportance) -> Self {
        self.importance = importance;
        self
    }

    /// The same agent, run off the frame.
    fn in_the_background(mut self) -> Self {
        self.phase = ExecutionPhase::BACKGROUND;
        self
    }

    fn last_lent(&self) -> &Lent {
        self.lent.last().expect("the agent was lent an envelope")
    }

    fn floor_cost(&self) -> Cost {
        self.rows
            .iter()
            .find(|row| row.id == self.floor)
            .map(|row| row.cost)
            .expect("the floor is one of the rows")
    }
}

impl Agent for Bidder {
    fn id(&self) -> AgentId {
        self.id
    }

    fn offer(&mut self, request: &OfferRequest) -> Offer {
        self.asked.push(request.clone());
        if self.late {
            let after = request.reply_by + Duration::from_millis(20);
            let now = Instant::now();
            if after > now {
                std::thread::sleep(after - now);
            }
        }
        Offer {
            agent: self.id,
            epoch: request.epoch,
            rows: self.rows.clone(),
            floor: self.floor,
            current: self.floor,
            health: self.health,
        }
    }

    fn apply(
        &mut self,
        epoch: Epoch,
        envelope: Option<&Envelope>,
        pin: Option<StrategyId>,
        allowed: Option<&[StrategyId]>,
    ) {
        self.lent.push(Lent {
            epoch,
            envelope: envelope.copied().unwrap_or_default(),
            pin,
            allowed: allowed.map(<[StrategyId]>::to_vec),
        });
    }

    fn report(&self) -> Report {
        Report {
            agent: self.id,
            epoch: self.lent.last().map_or(Epoch::default(), |lent| lent.epoch),
            row: self.floor,
            measured: PerDevice::default(),
            done: 1.0,
            health: self.health,
            over_budget: false,
            stalled: self.stalled,
            workload: None,
            switch: None,
            message: None,
        }
    }

    fn execution_timing(&self) -> ExecutionTiming {
        ExecutionTiming {
            phase: self.phase,
            importance: self.importance,
            ..Default::default()
        }
    }

    /// A bare place: GORNA never runs one.
    fn place(&self) -> Arc<Mutex<Place>> {
        Arc::clone(&self.place)
    }
}
