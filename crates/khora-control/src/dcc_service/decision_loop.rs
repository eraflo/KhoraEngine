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

//! Starting and stopping the DCC's decision thread — the cold-path loop that
//! ingests telemetry, runs the heuristics and re-arbitrates budgets.

use super::epoch_frames::EpochFrames;
use super::epochs::Epochs;
use super::forecast::CostForecast;
use super::governing::Governing;
use super::gpu_load::GpuLoad;
use super::shared::Shared;
use super::{DccConfig, DccService};
use crate::analysis::{AnalysisReport, HeuristicEngine};
use crate::budget_channel::BudgetChannel;
use crate::dcc_context::DccContext;
use crate::frame_target::display;
use crate::gorna::{GornaArbitrator, Policies, RoundRequest};
use crate::metrics::MetricStore;
use crossbeam_channel::Receiver;
use khora_core::agent::gorna::protocol::{Allocation, Envelope, Report, Trigger};
use khora_core::agent::gorna::{AgentId, EpochRecord};
use khora_core::agent::Agent;
use khora_core::sync::{LockExt, RwLockExt};
use khora_core::telemetry::{MetricId, TelemetryEvent};
use khora_data::ecs::layout::LayoutAdvisor;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// How often the DCC's thread reads its hardware monitor.
const HARDWARE_READ_PERIOD: Duration = Duration::from_secs(1);

impl DccService {
    /// Starts the DCC's decision thread; does nothing if it already runs.
    ///
    /// See the book: concepts/the-frame.md, "Two clocks, one channel".
    pub fn start(&mut self, event_rx: Receiver<TelemetryEvent>) {
        if self.shared.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let shared = Arc::clone(&self.shared);
        let config = self.config.clone();
        #[expect(
            clippy::disallowed_methods,
            reason = "RULES §5: the DCC tick thread is the concurrency authority, spawned once at start"
        )]
        let handle = thread::spawn(move || DecisionLoop::new(shared, config).run(&event_rx));

        self.handle = Some(handle);
    }

    /// Stops the DCC background thread.
    pub fn stop(&mut self) {
        self.shared.running.store(false, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// The decision thread's state, carried from one tick to the next.
pub(super) struct DecisionLoop {
    /// What the service reads and writes too.
    pub(super) shared: Arc<Shared>,
    pub(super) config: DccConfig,
    pub(super) store: MetricStore,
    pub(super) arbitrator: GornaArbitrator,
    /// When the DCC started: the planner reads workload trends in it.
    pub(super) started: Instant,
    /// When the next epoch opens, and what waits to open it.
    pub(super) epochs: Epochs,
    /// The developer's effective policies the last round read; others raise
    /// `PolicyChanged`.
    policies_read: Policies,
    /// How loaded the GPU is.
    pub(super) gpu_load: GpuLoad,
    /// What each agent is learnt to cost, read at the workload it last reported.
    pub(super) forecast: CostForecast,
    /// Each agent's latest report, for the journal.
    pub(super) reports: HashMap<AgentId, Report>,
    /// The latest wave plan from the hot path; empty until the scheduler
    /// publishes one, and under serial execution.
    pub(super) waves: Vec<Vec<AgentId>>,
    /// Turns per-component access telemetry into a layout recommendation.
    pub(super) layout_advisor: LayoutAdvisor,
    /// How much of the frame is lent, and what waits for an epoch to lend it.
    pub(super) governing: Governing,
    /// The channel the allocation in force was last published on.
    ///
    /// One connected since is handed it, so an allocation decided before the
    /// scheduler connected is not lost.
    published_on: Option<BudgetChannel>,
    /// When the hardware monitor was last read: its sensors are slow to read,
    /// and heat and charge move slowly.
    hardware_read: Option<Instant>,
    /// The frames run since the last epoch: the journal sums them up.
    pub(super) epoch_frames: EpochFrames,
}

impl DecisionLoop {
    /// Builds the thread's state, seeding the cost book with what a profile
    /// learnt on an earlier run.
    fn new(shared: Arc<Shared>, config: DccConfig) -> Self {
        let store = MetricStore::new();
        let mut arbitrator =
            GornaArbitrator::new(Duration::from_millis(config.agent_lock_timeout_ms));
        *arbitrator.planner_mut() = crate::gorna::planning::Planner::new(config.planning);
        *arbitrator.cost_book_mut() = crate::gorna::cost_book::CostBook::new(config.cost_book);
        // What a profile learnt on an earlier run seeds the book, for the
        // agents registered now.
        let seeded = std::mem::take(&mut *shared.seeded_costs.write_recovered());
        if !seeded.is_empty() {
            let agents = shared
                .registry
                .lock()
                .map(|registry| registry.all_ids())
                .unwrap_or_default();
            arbitrator.cost_book_mut().seed(&seeded, &agents);
        }
        *shared.learnt_costs.write_recovered() = arbitrator.cost_book().export();
        let governing = Governing::new(config.frame_governor);
        Self {
            shared,
            config,
            store,
            arbitrator,
            started: Instant::now(),
            epochs: Epochs::default(),
            policies_read: Policies::default(),
            gpu_load: GpuLoad::default(),
            forecast: CostForecast::default(),
            reports: HashMap::new(),
            waves: Vec::new(),
            layout_advisor: LayoutAdvisor::default(),
            governing,
            published_on: None,
            hardware_read: None,
            epoch_frames: EpochFrames::default(),
        }
    }

    /// Ticks at the configured rate until the service stops.
    fn run(mut self, event_rx: &Receiver<TelemetryEvent>) {
        log::info!("DCC Service thread started.");
        let tick_duration = Duration::from_secs_f32(1.0 / self.config.tick_rate as f32);

        while self.shared.running.load(Ordering::Relaxed) {
            let start_time = Instant::now();
            self.tick(event_rx);
            let elapsed = start_time.elapsed();
            if elapsed < tick_duration {
                thread::sleep(tick_duration - elapsed);
            }
        }
        log::info!("DCC Service thread stopped.");
    }

    fn tick(&mut self, event_rx: &Receiver<TelemetryEvent>) {
        self.read_hardware();
        let frames = self.ingest(event_rx);
        let (mut report, mut ctx_copy) = self.analyze();

        // The governor aims for the cadence's setpoint, never the target the
        // forecast below tightens: the forecast acts on what GORNA shares,
        // and counting it in the governor's target as well would cut the
        // same overrun twice.
        self.tighten_to_forecast(&mut report);
        if report.death_spiral_detected {
            self.epochs.raise(Trigger::Safety);
        } else if report.needs_negotiation {
            self.epochs.raise(Trigger::Pressure);
        }

        let multiplier = self.govern(&frames, &mut report, &mut ctx_copy);

        // A multiplier moved either way re-arbitrates: pressure drives
        // downgrades, this drives recovery once the frames have room.
        if self.governing.moved_from_issued(multiplier) {
            self.epochs.raise(Trigger::FrameGovernor);
        }

        for alert in &report.alerts {
            log::info!("DCC Analysis: {}", alert);
        }

        self.hand_in_force_to_new_channel();

        // GORNA. Only the agents of the families on take part; a
        // due trigger opens an epoch. The allocation is published
        // for the scheduler, which lends it at its next frame
        // start: this thread never lends.
        let agents: Vec<Arc<Mutex<dyn Agent>>> = {
            let registry = self.shared.registry.lock_recovered();
            registry.iter_active(&ctx_copy.inactive).cloned().collect()
        };
        self.epochs.observe(&agents);
        if self.policies_changed() {
            self.epochs.raise(Trigger::PolicyChanged);
        }
        if agents.is_empty() {
            self.governing.no_agent();
        }

        // A replay publishes the recorded allocations, one a tick, in
        // order, until the trace is exhausted.
        if !self.replay_next(&agents, multiplier) {
            // A round stays open until a frame start lends its allocation:
            // none refreshes before.
            let lending = self.shared.channel().is_some_and(|c| c.waiting());
            if !agents.is_empty() && !lending {
                self.epochs.refresh(self.config.refresh_every_ticks);
            }
            let min_ticks = self.config.min_epoch_ticks;
            let mut due = self.epochs.due(min_ticks).filter(|_| !agents.is_empty());
            // A policy put back before its round: the round would read the
            // rules the last one read.
            if due == Some(Trigger::PolicyChanged) && !self.policies_changed() {
                self.epochs.withdraw(Trigger::PolicyChanged);
                due = self.epochs.due(min_ticks).filter(|_| !agents.is_empty());
            }
            if let Some(trigger) = due {
                self.open_epoch(trigger, &agents, &ctx_copy, &report, multiplier);
            }
        }

        // What the book has learnt, for the host to keep across runs.
        *self.shared.learnt_costs.write_recovered() = self.arbitrator.cost_book().export();
    }

    /// Reads the hardware monitor into the context, at most once a
    /// [`HARDWARE_READ_PERIOD`].
    ///
    /// A sensor read can take milliseconds, and none of it may land in a
    /// frame. See the book: concepts/telemetry.md, "The hardware".
    fn read_hardware(&mut self) {
        if !(self.hardware_read).is_none_or(|at| at.elapsed() >= HARDWARE_READ_PERIOD) {
            return;
        }
        let monitor = self.shared.hardware_monitor.read_recovered().clone();
        if let Some(monitor) = monitor {
            // Read before the context is locked: the frame's
            // thread reads it every frame, and must never wait
            // on a sensor.
            monitor.refresh();
            let (thermal, battery, cpu_load) = (
                monitor.thermal_status(),
                monitor.battery_level(),
                monitor.cpu_load(),
            );
            let mut ctx = self.shared.context.write_recovered();
            ctx.hardware.thermal = thermal;
            ctx.hardware.battery = battery;
            ctx.hardware.cpu_load = cpu_load;
            self.hardware_read = Some(Instant::now());
        }
    }

    /// Runs the heuristics on the context; returns their report and a copy of
    /// the context they read.
    fn analyze(&mut self) -> (AnalysisReport, DccContext) {
        let mut ctx = self.shared.context.write_recovered();
        let (cadence, changed) = (self.governing).aim(&ctx.hardware, ctx.frame_target);
        if changed {
            log::info!(
                "DCC: aiming for {:.2} ms a frame, {} period(s) of the display",
                cadence.setpoint().as_secs_f64() * 1_000.0,
                cadence.periods
            );
            self.epochs.raise(Trigger::FrameTarget);
        }
        ctx.setpoint = cadence.setpoint();
        // The tracking allocator's figures give the memory pressure
        // the heuristics read.
        let mem_bytes = (self.store).get_average(&MetricId::new("memory", "current_bytes"));
        ctx.hardware.current_ram_bytes = (mem_bytes > 0.0).then_some(mem_bytes as u64);
        ctx.hardware.memory_budget_bytes = self.config.memory_budget_bytes;
        ctx.refresh_memory_pressure();
        ctx.hardware.gpu_load = self.gpu_load.read(&self.store, cadence.setpoint());
        let report = HeuristicEngine.analyze(&ctx, &self.store);
        (report, ctx.clone())
    }

    /// Tightens the target GORNA shares when the cost models forecast a
    /// breach, so it downgrades before the frame overruns.
    ///
    /// See the book: concepts/arbiter.md, "The cost model and the frame governor".
    fn tighten_to_forecast(&mut self, report: &mut AnalysisReport) {
        if let Some(predicted_ms) =
            (self.forecast).frame_ms(&self.waves, self.arbitrator.background())
        {
            if predicted_ms > report.suggested_latency_ms as f64 {
                let ratio =
                    (report.suggested_latency_ms as f64 / predicted_ms).clamp(0.5, 1.0) as f32;
                report.alerts.push(format!(
                    "Cost-model forecast {:.1}ms > budget {:.1}ms — tightening to {:.1}ms",
                    predicted_ms,
                    report.suggested_latency_ms,
                    report.suggested_latency_ms * ratio
                ));
                report.suggested_latency_ms *= ratio;
                self.epochs.raise(Trigger::ForecastBreach);
            }
        }
    }

    /// Hands the allocation in force to a channel connected since the last tick.
    fn hand_in_force_to_new_channel(&mut self) {
        if let Some(channel) = self.shared.channel() {
            if !self.published_on.as_ref().is_some_and(|on| on.is(&channel)) {
                if let Some(allocation) = self.arbitrator.in_force() {
                    channel.publish(allocation.clone());
                }
                self.published_on = Some(channel);
            }
        }
    }

    /// Publishes the epoch a replay lends next; returns whether one was left.
    ///
    /// Taken and published under the replay's lock: a trace filed meanwhile starts
    /// at its first epoch, and once a stop returned nothing more is published.
    fn replay_next(&mut self, agents: &[Arc<Mutex<dyn Agent>>], multiplier: f32) -> bool {
        let shared = Arc::clone(&self.shared);
        let mut replay = shared.replay.lock_recovered();
        let Some(record) = replay.pop_front() else {
            return false;
        };
        self.arbitrator.reissue(&record);
        if let Some(view) = self.arbitrator.view(true) {
            shared.decision_watch.publish(view);
        }
        let epoch = record.allocation.epoch;
        // Read under the lock: a trace filed after a channel was connected is
        // lent whole on that one.
        if let Some(channel) = shared.channel() {
            channel.publish_in_turn(record.allocation);
        }
        drop(replay);
        // Named here too: a replay filed in the middle of a tick came after
        // the governor looked for one.
        self.governing.follow_replay(true);
        self.epochs.replayed(agents);
        self.epoch_frames.clear();
        self.epochs.set_in_force(epoch);
        // A replayed allocation was decided before the
        // governor's change: it does not lend it.
        self.governing.issued(multiplier);
        true
    }

    /// Runs a GORNA round, journals it while decisions are recorded, and
    /// publishes its allocation.
    fn open_epoch(
        &mut self,
        trigger: Trigger,
        agents: &[Arc<Mutex<dyn Agent>>],
        ctx_copy: &DccContext,
        report: &AnalysisReport,
        multiplier: f32,
    ) {
        let policies = self.shared.policies.read_recovered().clone();
        // Each cost model's class reads its agent's workload
        // trend into a growth over the horizon.
        for (id, class) in self.forecast.classes() {
            self.arbitrator.planner_mut().observe_class(id, class);
        }
        // The target the frames since the last epoch ran under,
        // and the envelopes the round opens with.
        let ran_under = self.arbitrator.target();
        let in_force = (self.arbitrator.in_force())
            .map(|allocation| allocation.envelopes.clone())
            .unwrap_or_default();
        // What the pace weighs a shorter frame by: read by the round itself.
        let least_target = (self.governing).least_target(display(&ctx_copy.hardware).1);
        let allocation = self.arbitrator.allocate(&RoundRequest {
            context: ctx_copy,
            report,
            trigger,
            agents,
            policies: &policies,
            waves: &self.waves,
            least_target,
        });
        if let Some(view) = self.arbitrator.view(false) {
            self.shared.decision_watch.publish(view);
        }
        self.epochs.opened(agents);
        self.epochs.set_in_force(allocation.epoch);
        self.governing.issued(multiplier);
        self.governing.lent_by(allocation.epoch);
        let recorded_since = self.shared.recording.read_recovered().since();
        // A journal begun while the round was open holds none of the frames
        // kept for the one before.
        self.epoch_frames.follow(recorded_since);
        if let Some(since) = recorded_since {
            let journal = Journal {
                since,
                ran_under,
                in_force,
                policies: &policies,
            };
            self.record_epoch(&allocation, report, journal);
        }
        if let Some(channel) = self.shared.channel() {
            channel.publish(allocation);
        }
        self.policies_read = policies.effective();
    }

    /// Returns whether the developer's effective modes or hints differ from
    /// those the last round read.
    ///
    /// An agent given no mode runs the default one, and one given no hint the
    /// default hints: setting either to its default changes nothing. See the
    /// book: concepts/gorna-protocol.md, "Epochs and triggers".
    fn policies_changed(&self) -> bool {
        self.shared.policies.read_recovered().effective() != self.policies_read
    }

    /// Appends the round just run to the recorded trace.
    fn record_epoch(&mut self, allocation: &Allocation, report: &AnalysisReport, journal: Journal) {
        let Journal {
            since,
            ran_under,
            in_force,
            policies,
        } = journal;
        // Before the first round, the frames ran under no
        // target yet: the first one stands for it.
        let ran_under = if ran_under.is_zero() {
            self.arbitrator.target()
        } else {
            ran_under
        };
        let frames = self.epoch_frames.take(ran_under);
        let arbitrator = &self.arbitrator;
        let (policies, hints) = policies.by_agent();
        // A recording stopped or started again since keeps nothing of this round.
        self.shared.recording.write_recovered().push(
            since,
            EpochRecord {
                allocation: allocation.clone(),
                target: arbitrator.target(),
                offers: arbitrator.offers().to_vec(),
                reports: by_agent(&self.reports)
                    .into_iter()
                    .map(|(_, run)| run)
                    .collect(),
                waves: self.waves.clone(),
                policies,
                hints,
                reasons: report.alerts.clone(),
                why: arbitrator.why().clone(),
                importance: arbitrator.importance().to_vec(),
                corrections: arbitrator.corrections().to_vec(),
                memory: arbitrator.memory(),
                background: arbitrator.background().to_vec(),
                at: since.elapsed(),
                frames,
                in_force,
                planning: arbitrator.planning().clone(),
                planned: arbitrator.planned().to_vec(),
            },
        );
    }
}

/// What a round's journal entry reads beyond the arbitrator.
struct Journal<'a> {
    /// When the journal began.
    since: Instant,
    /// The target the frames since the last epoch ran under.
    ran_under: Duration,
    /// The envelopes the round opened with.
    in_force: Vec<(AgentId, Envelope)>,
    /// The developer's rules the round read.
    policies: &'a Policies,
}

/// Returns `map`'s entries in the agents' order, so a journal reads the same from one
/// run to the next.
fn by_agent<T: Clone>(map: &HashMap<AgentId, T>) -> Vec<(AgentId, T)> {
    let mut entries: Vec<(AgentId, T)> =
        map.iter().map(|(id, value)| (*id, value.clone())).collect();
    entries.sort_by_key(|(id, _)| *id);
    entries
}
