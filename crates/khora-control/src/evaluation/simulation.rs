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

//! The engine, simulated: agents of quoted rows whose true cost differs
//! from their quotes, a host part, the frame governor, the arbiter and the
//! DCC's 50 ms tick, in frame time. No thread, no wall clock.

use std::time::{Duration, Instant};

use khora_core::agent::gorna::protocol::{
    Allocation, CostBasis, Epoch, Offer, OfferRow, Report, Trigger,
};
use khora_core::agent::gorna::{AdaptationMode, AgentHints, AgentId, StrategyId};
use khora_core::agent::AgentImportance;
use khora_core::lane::cost::{Cost, PerDevice, PerLink};

use super::sim_log::SimLog;
use super::truth::Truth;
use super::Arbiters;
use crate::cost_model::ComplexityClass;
use crate::dcc_service::FRAME_TIME_MIN_SAMPLES;
use crate::gorna::arbiter::Arbiter;
use crate::gorna::cost_book::{correct_bid, CostBook, CostBookConfig};
use crate::gorna::in_quotes::{lend_in_quotes, Lending};
use crate::gorna::planning::{Planner, PlanningConfig};
use crate::gorna::{Bid, Round};
use crate::governor::{FrameGovernor, GovernorConfig};

/// How long a switch of row takes to prepare, when the agent does not say.
const DEFAULT_PREPARE: u64 = 2_000;

/// The DCC's tick, in frame time: 20 Hz.
const TICK: Duration = Duration::from_millis(50);

/// An agent of the simulation.
#[derive(Debug, Clone)]
pub struct SimAgent {
    /// Its name.
    pub name: &'static str,
    /// `(id, quoted µs on the host, quality)`, floor first.
    pub rows: Vec<(StrategyId, u64, f32)>,
    /// True cost ÷ quote, per row (empty = 1.0 each).
    pub bias: Vec<f64>,
    /// The µs a switch to each row takes to prepare (empty = 2 000 each).
    pub prepare: Vec<u64>,
}

impl SimAgent {
    /// Creates `name`, offering `rows` that cost what they quote.
    pub fn new(name: &'static str, rows: Vec<(StrategyId, u64, f32)>) -> Self {
        Self {
            name,
            rows,
            bias: Vec::new(),
            prepare: Vec::new(),
        }
    }
}

impl SimAgent {
    /// Returns this agent's bid for `epoch` under `load`: its rows at their quotes,
    /// which follow the load, `Important`, learning.
    fn bid(&self, epoch: Epoch, running: usize, load: f64) -> Bid {
        Bid {
            offer: Offer {
                agent: AgentId::new(self.name),
                epoch,
                rows: (self.rows.iter())
                    .map(|&(id, cpu_us, quality)| OfferRow {
                        id,
                        cost: Cost {
                            time: PerDevice {
                                cpu: Duration::from_secs_f64(cpu_us as f64 * load / 1_000_000.0),
                                ..PerDevice::default()
                            },
                            ..Cost::default()
                        },
                        quality,
                        confidence: CostBasis::Measured,
                    })
                    .collect(),
                floor: self.rows[0].0,
                current: self.rows[running.min(self.rows.len() - 1)].0,
                health: 1.0,
            },
            importance: AgentImportance::Important,
            mode: AdaptationMode::Learning,
            hints: AgentHints::default(),
            kept: None,
            late: false,
        }
    }

    /// Returns the row this agent runs under `allocation` and `load`: the best
    /// quality whose quote its envelope's host time fits, else its floor.
    fn runs(&self, allocation: &Allocation, load: f64) -> usize {
        let lent = (allocation.envelopes.iter())
            .find(|(id, _)| *id == AgentId::new(self.name))
            .map_or(Duration::ZERO, |(_, envelope)| envelope.time.cpu);
        (0..self.rows.len())
            .filter(|&row| self.quote(row).as_secs_f64() * load <= lent.as_secs_f64())
            .max_by(|&a, &b| self.rows[a].2.total_cmp(&self.rows[b].2))
            .unwrap_or(0)
    }

    /// Returns how long a switch to row `row` takes to prepare.
    fn prepare(&self, row: usize) -> Duration {
        Duration::from_micros(self.prepare.get(row).copied().unwrap_or(DEFAULT_PREPARE))
    }

    /// Returns what row `row` quotes.
    fn quote(&self, row: usize) -> Duration {
        Duration::from_micros(self.rows[row].1)
    }

    /// Returns what row `row` costs for each microsecond it quotes.
    fn bias(&self, row: usize) -> f64 {
        self.bias.get(row).copied().unwrap_or(1.0)
    }
}

/// A decision of the governor, and the epoch it opened.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimDecision {
    /// The frame time it was made at.
    pub at: Duration,
    /// The multiplier decided.
    pub multiplier: f32,
    /// Whether the allocation left a lever: some agent above its floor.
    pub lever: bool,
}

/// One frame of the simulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimFrame {
    /// The frame time it started at.
    pub at: Duration,
    /// How long it lasted.
    pub time: Duration,
}

/// What a simulation measures.
#[derive(Debug, Clone, PartialEq)]
pub struct SimMetrics {
    /// Frames run.
    pub frames: u64,
    /// Frames over the setpoint.
    pub frames_over: u64,
    /// Frames over the setpoint once the engine runs on what it learnt.
    ///
    /// Not counted: those before the governor's first decision, and those
    /// within half a second of a load's step (more than a tenth at once).
    pub frames_over_steady: u64,
    /// The longest frame.
    pub worst_frame: Duration,
    /// The mean weighed quality of the rows run.
    pub quality_mean: f64,
    /// Row changes per minute of frame time.
    pub row_changes_per_minute: f64,
    /// Mean |quote − true cost| / true cost of the rows run.
    pub prediction_error: f64,
    /// The mean time a decision took, on the wall clock.
    pub decision_time_mean: Duration,
    /// The longest time a decision took, on the wall clock.
    pub decision_time_max: Duration,
    /// How many plans the shield refused.
    pub refusals: usize,
    /// How many decisions were made.
    pub decisions: usize,
}

/// The engine, simulated.
pub struct Simulation {
    governor: FrameGovernor,
    arbiter: Arbiter,
    /// What the planned arbiter learns between rounds; `None` for a set
    /// that decides the frame alone.
    planner: Option<Planner>,
    /// What the planned set learns of each row's measured time against its
    /// quote; `None` for a set that plans on the quotes.
    book: Option<CostBook>,
    agents: Vec<Running>,
    /// What the work truly takes.
    truth: Truth,
    /// The last epoch decided.
    epoch: Epoch,
    /// Whether the allocation in force at the DCC leaves some agent above its floor.
    lever: bool,
    /// An allocation published, lent at the next frame start.
    published: Option<Allocation>,
    /// The epoch of the allocation last lent: the rows run under it.
    lent: Epoch,
    /// The frame time elapsed.
    clock: Duration,
    /// What the run measures.
    log: SimLog,
}

impl Simulation {
    /// Builds the engine with `agents` and a host part of `host`, deciding through
    /// `arbiters`, its noise drawn from `seed`.
    ///
    /// Its first epoch is decided at the governor's resting multiplier and
    /// runs from the first frame.
    pub fn new(
        cfg: GovernorConfig,
        agents: Vec<SimAgent>,
        host: Duration,
        arbiters: Arbiters,
        seed: u64,
    ) -> Self {
        // Each agent's true cost grows with its load, linearly.
        let planner =
            matches!(arbiters, Arbiters::Planned | Arbiters::PlannedOnQuotes).then(|| {
                let mut planner = Planner::new(PlanningConfig::default());
                for agent in &agents {
                    planner.observe_class(AgentId::new(agent.name), ComplexityClass::Linear);
                }
                planner
            });
        let mut sim = Self {
            governor: FrameGovernor::new(cfg),
            arbiter: arbiters.arbiter(),
            planner,
            book: (arbiters == Arbiters::Planned).then(|| CostBook::new(CostBookConfig::default())),
            agents: (agents.into_iter())
                .map(|agent| Running {
                    agent,
                    load: 1.0,
                    chosen: 0,
                    row: 0,
                })
                .collect(),
            truth: Truth::new(host, seed),
            epoch: Epoch(0),
            lever: false,
            published: None,
            lent: Epoch(0),
            clock: Duration::ZERO,
            log: SimLog::default(),
        };
        let first = sim.allocate(Trigger::Initial, sim.governor.multiplier());
        for running in &mut sim.agents {
            running.chosen = running.agent.runs(&first, running.load);
            running.row = running.chosen;
        }
        sim.lent = first.epoch;
        sim.lever = first.lever;
        sim
    }

    /// Returns the same engine whose true costs vary by `noise`, relative: each
    /// frame, each cost is drawn within ±`noise` of its mean.
    pub fn with_noise(mut self, noise: f64) -> Self {
        self.truth.set_noise(noise);
        self
    }

    /// Sets the frame's time outside every agent, from the next frame on.
    pub fn set_host(&mut self, host: Duration) {
        self.truth.set_host(host);
    }

    /// Multiplies agent `agent`'s true cost by `load`, from the next frame
    /// on. An agent the simulation does not hold is ignored.
    pub fn set_load(&mut self, agent: usize, load: f64) {
        if let Some(running) = self.agents.get_mut(agent) {
            let load = load.max(0.0);
            // A step, not a ramp: the load moves by more than a tenth at
            // once.
            if (load - running.load).abs() > 0.1 * running.load {
                self.log.load_steps.push(self.clock);
            }
            running.load = load;
        }
    }

    /// Makes the next frame last `frame`.
    pub fn hitch(&mut self, frame: Duration) {
        self.truth.hitch(frame);
    }

    /// Runs for `secs` seconds of frame time, a DCC tick at a time.
    pub fn run_for(&mut self, secs: f64) {
        let until = self.clock + Duration::from_secs_f64(secs.max(0.0));
        while self.clock < until {
            self.tick();
        }
    }

    /// Returns the frame time elapsed.
    pub fn clock(&self) -> Duration {
        self.clock
    }

    /// Returns the governor's multiplier.
    pub fn multiplier(&self) -> f32 {
        self.governor.multiplier()
    }

    /// Returns every decision of the governor so far.
    pub fn decisions(&self) -> &[SimDecision] {
        &self.log.decisions
    }

    /// Returns every frame so far.
    pub fn frames(&self) -> &[SimFrame] {
        &self.log.frames
    }

    /// Returns each row change: when, and which agent.
    pub fn switches(&self) -> &[(Duration, usize)] {
        &self.log.switches
    }

    /// Returns the margin each round was planned with, in order, the first epoch's
    /// included; empty for a set that plans nothing beyond the frame.
    pub fn margins(&self) -> &[Duration] {
        &self.log.margins
    }

    /// Returns what the run so far measures.
    pub fn metrics(&self) -> SimMetrics {
        self.log.metrics(self.clock)
    }

    /// Returns the allocation the arbiter decides for a target of `multiplier` × the
    /// setpoint.
    fn allocate(&mut self, trigger: Trigger, multiplier: f32) -> Allocation {
        self.epoch = Epoch(self.epoch.0 + 1);
        let epoch = self.epoch;
        let mut bids: Vec<Bid> = (self.agents.iter())
            .map(|running| (running.agent).bid(epoch, running.row, running.load))
            .collect();
        let offers: Vec<Offer> = bids.iter().map(|bid| bid.offer.clone()).collect();
        let planning = (self.planner.as_ref())
            .map(|planner| planner.planning(&offers, epoch))
            .unwrap_or_default();
        if self.planner.is_some() {
            self.log.margins.push(planning.margin);
        }
        // The planned set plans each row at the time the book learnt it
        // takes; the others at its quote.
        let corrections = (self.book.as_ref())
            .map(|book| book.corrections(&offers))
            .unwrap_or_default();
        let caution = planning.caution;
        for bid in &mut bids {
            correct_bid(bid, &corrections, caution);
        }
        let round = Round {
            epoch,
            trigger,
            target: setpoint().mul_f64(f64::from(multiplier)),
            memory: PerDevice::default(),
            link_rate: PerLink::default(),
            waves: &[],
            background: &[],
            bids: &bids,
            planning,
        };
        let started = Instant::now();
        let mut decision = self.arbiter.decide(&round);
        // Lent in the agents' quoted units, held to the plan at their quotes.
        lend_in_quotes(
            &mut decision.allocation,
            &Lending {
                quoted: &offers,
                bids: &bids,
                planned: &decision.rows,
                kept: &decision.kept,
                held: &[],
                corrections: &corrections,
                caution,
            },
        );
        (self.log).round(started.elapsed(), decision.refused.len());
        decision.allocation
    }

    /// Runs one frame: the rows chosen at the previous lend run, the allocation
    /// published since is lent, and the governor observes the frame.
    fn frame(&mut self) -> Duration {
        let published = self.published.take();
        if let Some(allocation) = &published {
            self.lent = allocation.epoch;
        }
        let mut agents_time = Duration::ZERO;
        let mut reports = Vec::with_capacity(self.agents.len());
        for (index, running) in self.agents.iter_mut().enumerate() {
            let switched = running.row != running.chosen;
            if switched {
                self.log.switches.push((self.clock, index));
            }
            running.row = running.chosen;
            if let Some(allocation) = &published {
                running.chosen = running.agent.runs(allocation, running.load);
            }
            let (agent, row) = (&running.agent, running.row);
            // The lane's quote follows its load, as its cost() follows its
            // workload; what it truly takes is that, biased, and drawn.
            let quote = agent.quote(row).as_secs_f64() * running.load;
            let truth = self.truth.draw(quote * agent.bias(row));
            let factor = (self.book.as_ref()).map_or(1.0, |book| {
                book.correction(AgentId::new(agent.name), agent.rows[row].0)
                    .factor
            });
            self.log.row_ran(agent.rows[row].2, factor * quote, truth);
            agents_time += truth;
            // The quote stands for the workload; a row's preparation is
            // reported on its first run after a switch.
            reports.push(Report {
                agent: AgentId::new(agent.name),
                epoch: self.lent,
                row: agent.rows[row].0,
                measured: PerDevice {
                    cpu: truth,
                    ..PerDevice::default()
                },
                done: 1.0,
                health: 1.0,
                over_budget: false,
                stalled: false,
                workload: Some(quote * 1_000_000.0),
                switch: switched.then(|| agent.prepare(row)),
                message: None,
            });
        }
        let time = self.truth.frame(agents_time);
        let kept = self.governor.observe(time, setpoint());
        if let Some(book) = self.book.as_mut() {
            for report in &reports {
                book.observe_report(report);
            }
        }
        if let Some(planner) = self.planner.as_mut() {
            for report in &reports {
                planner.observe_report(report, self.clock);
            }
            // The frames the governor keeps: no hitch, a load frame bounded.
            if let Some(kept) = kept {
                planner.observe_frame(kept, setpoint());
            }
        }
        self.log.frames.push(SimFrame {
            at: self.clock,
            time,
        });
        self.clock += time;
        time
    }

    /// Runs one DCC tick: frames for 50 ms of frame time (one at least), then a
    /// decision once the DCC has seen enough frames; a change opens an epoch.
    fn tick(&mut self) {
        let mut ticked = Duration::ZERO;
        while ticked < TICK {
            ticked += self.frame();
        }
        if self.log.frames.len() < FRAME_TIME_MIN_SAMPLES {
            return;
        }
        if let Some(multiplier) = self.governor.decide(setpoint(), !self.lever) {
            let allocation = self.allocate(Trigger::FrameGovernor, multiplier);
            self.log.decisions.push(SimDecision {
                at: self.clock,
                multiplier,
                lever: allocation.lever,
            });
            self.lever = allocation.lever;
            self.published = Some(allocation);
        }
    }
}

/// An agent of a running simulation.
struct Running {
    agent: SimAgent,
    /// What multiplies its true cost.
    load: f64,
    /// The row it chose at the last lend: it runs from the next frame on.
    chosen: usize,
    /// The row the frames run.
    row: usize,
}

/// Returns the governor's setpoint: a 60 Hz frame.
pub(super) fn setpoint() -> Duration {
    Duration::from_secs_f64(1.0 / 60.0)
}
