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

//! Central service for the Dynamic Context Core.

use crate::budget_channel::BudgetChannel;
use crate::dcc_context::DccContext;
use crate::frame_target::FrameTarget;
use crossbeam_channel::{Receiver, Sender};
use khora_core::agent::Agent;
use khora_core::platform::HardwareMonitor;
use khora_core::sync::{LockExt, RwLockExt};
use khora_core::telemetry::TelemetryEvent;
use khora_data::ecs::layout::LayoutRecommendation;
use std::sync::Arc;
use std::thread;
use std::time::Instant;

use crate::agent_registry::AgentRegistry;
use khora_core::agent::gorna::{AdaptationMode, AgentHints, AgentId, DecisionTrace, EngineHint};
use shared::Shared;
use std::collections::HashMap;
use std::sync::Mutex;

mod config;
mod decision_loop;
mod epoch_frames;
mod epochs;
mod forecast;
mod governing;
mod gpu_load;
mod inbox;
mod measured;
mod recording;
mod shared;

pub use config::DccConfig;

/// Number of recent `(n, time)` samples each per-agent cost model retains.
const COST_MODEL_CAPACITY: usize = 64;

/// Minimum frame-time samples before the governor decides. Below this it holds
/// its multiplier rather than reacting to thin data.
pub(crate) const FRAME_TIME_MIN_SAMPLES: usize = 10;

/// How far the published multiplier must move for the DCC to re-arbitrate: any real move.
///
/// The governor moves it by whole steps, so this only tells a change from none.
const MULTIPLIER_EPSILON: f32 = 1e-4;

/// The Dynamic Context Core service.
///
/// Manages the cold-path analysis loop, GORNA arbitration, and agent coordination.
pub struct DccService {
    config: DccConfig,
    handle: Option<thread::JoinHandle<()>>,
    event_tx: Sender<TelemetryEvent>,
    /// What the decision thread reads and writes too.
    shared: Arc<Shared>,
}

impl DccService {
    /// Creates a new DCC service.
    pub fn new(config: DccConfig) -> (Self, Receiver<TelemetryEvent>) {
        let (tx, rx) = crossbeam_channel::bounded(config.telemetry_buffer_size);
        let service = Self {
            config,
            handle: None,
            event_tx: tx,
            shared: Arc::default(),
        };
        (service, rx)
    }

    /// Sets the [`AdaptationMode`] for an agent, from any thread.
    ///
    /// A mode other than the one the last round read opens a round
    /// (`Trigger::PolicyChanged`) once the epoch has lasted its minimum. See the
    /// book: concepts/gorna.md, "`AdaptationMode` — the developer-control surface".
    pub fn set_adaptation_mode(&self, agent_id: AgentId, mode: AdaptationMode) {
        (self.shared.policies.write_recovered()).set_mode(agent_id, mode);
    }

    /// Returns the [`AdaptationMode`] configured for an agent (default `Learning`).
    pub fn adaptation_mode(&self, agent_id: AgentId) -> AdaptationMode {
        self.shared.policies.read_recovered().mode(agent_id)
    }

    /// Applies a developer [`EngineHint`] biasing GORNA arbitration, from any thread.
    ///
    /// A hint that changes what the last round read opens a round
    /// (`Trigger::PolicyChanged`) once the epoch has lasted its minimum. Hints
    /// accumulate per agent, the latest of each kind winning, until
    /// [`clear_agent_hints`](Self::clear_agent_hints); a `Manual` pin and the
    /// `Safety` allocation still win. A NaN value or a non-finite weight is
    /// refused and logged: it would make every round's shares meaningless.
    pub fn set_hint(&self, hint: EngineHint) {
        let usable = match hint {
            EngineHint::Cap { max_ms, .. } => !max_ms.is_nan(),
            EngineHint::Prioritize { weight, .. } => weight.is_finite(),
        };
        if !usable {
            log::warn!("DCC: hint {hint:?} refused: its value is not a usable number");
            return;
        }
        self.shared.policies.write_recovered().hint(hint);
    }

    /// Clears all developer hints for an agent; a round opens (`Trigger::PolicyChanged`) if it had any.
    pub fn clear_agent_hints(&self, agent_id: AgentId) {
        (self.shared.policies.write_recovered()).clear_hints(agent_id);
    }

    /// Returns a snapshot of the accumulated per-agent hints.
    pub fn hints(&self) -> HashMap<AgentId, AgentHints> {
        self.shared.policies.read_recovered().all_hints().clone()
    }

    /// Returns a snapshot of the layout recommendation per component.
    ///
    /// Advice only: the DCC never repacks.
    pub fn layout_recommendations(&self) -> HashMap<String, LayoutRecommendation> {
        (self.shared.layout_recommendations.read_recovered()).clone()
    }

    /// Starts recording each epoch's allocation into a fresh trace, from the next tick.
    ///
    /// The trace replays bit for bit with [`replay_decisions`](Self::replay_decisions).
    pub fn start_decision_recording(&self) {
        (self.shared.recording.write_recovered()).start(Instant::now());
    }

    /// Stops recording and returns the captured [`DecisionTrace`].
    pub fn stop_decision_recording(&self) -> DecisionTrace {
        self.shared.recording.write_recovered().stop()
    }

    /// Returns a snapshot of the decisions recorded so far (glass-box; safe any time).
    pub fn recorded_decisions(&self) -> DecisionTrace {
        self.shared.recording.read_recovered().trace().clone()
    }

    /// Begins replaying `trace`, one recorded allocation a tick, asking for no offer.
    ///
    /// Live rounds resume once the trace is exhausted. Filed while another replay
    /// runs, it takes the place of what that one had left.
    pub fn replay_decisions(&self, trace: DecisionTrace) {
        *self.shared.replay.lock_recovered() = trace.epochs.into();
    }

    /// Stops any replay in progress, returning to live arbitration.
    ///
    /// The replayed epochs the scheduler has not taken yet are withdrawn.
    pub fn stop_replay(&self) {
        let mut replay = self.shared.replay.lock_recovered();
        replay.clear();
        // Withdrawn under the replay's lock: a trace filed next keeps its epochs.
        if let Some(channel) = self.shared.channel() {
            channel.withdraw_in_turn();
        }
    }

    /// Returns whether a replay is currently in progress (trace not yet exhausted).
    pub fn is_replaying(&self) -> bool {
        self.shared.is_replaying()
    }

    /// Connects the DCC to the scheduler's channel, where it publishes each allocation.
    ///
    /// Connected before or after [`start`](Self::start), it carries the next one.
    pub fn connect_budget_channel(&mut self, channel: BudgetChannel) {
        *self.shared.budget_channel.write_recovered() = Some(channel);
    }

    /// Gives the DCC the monitor it reads heat, battery and CPU load from.
    ///
    /// The DCC's thread reads it on its first tick and about once a second
    /// after, so a slow sensor never lands in a frame.
    pub fn set_hardware_monitor(&self, monitor: Arc<dyn HardwareMonitor>) {
        *self.shared.hardware_monitor.write_recovered() = Some(monitor);
    }

    /// Sets the refresh rate of the display the window is on, from any thread.
    ///
    /// A rate that changes the frame time aimed for opens a round. `None` is an
    /// unknown display, taken as 60 Hz.
    pub fn set_display_hz(&self, hz: Option<f32>) {
        self.shared.context.write_recovered().hardware.display_hz = hz;
    }

    /// Sets the frame rate the application aims for, from any thread.
    ///
    /// A target that changes the frame time aimed for opens a round.
    pub fn set_frame_target(&self, target: FrameTarget) {
        if let FrameTarget::Rate(rate) = target {
            if !(rate.is_finite() && rate > 0.0) {
                log::warn!("DCC: {rate} frames a second is no frame rate; following the display");
            }
        }
        self.shared.context.write_recovered().frame_target = target;
    }

    /// Hands the DCC what a profile learnt of this machine, for its cost book.
    ///
    /// Call before [`start`](Self::start): its thread reads the rows once, as
    /// it starts, matching them by agent name to the agents registered then; a
    /// row naming none is ignored, and a call after `start` does nothing.
    pub fn seed_cost_book(&self, rows: Vec<khora_core::agent::gorna::ProfileRow>) {
        *self.shared.seeded_costs.write_recovered() = rows;
    }

    /// Returns every row the cost book has learnt, by agent name.
    ///
    /// The DCC's thread publishes it at least once an epoch.
    pub fn learnt_costs(&self) -> Vec<khora_core::agent::gorna::ProfileRow> {
        self.shared.learnt_costs.read_recovered().clone()
    }

    /// Returns the handle on the DCC's last decision, readable from any thread.
    ///
    /// Published after each live round and each replayed epoch.
    pub fn decision_watch(&self) -> khora_core::agent::gorna::DecisionWatch {
        self.shared.decision_watch.clone()
    }

    /// Returns the monitor the DCC reads the hardware from, if it was given one.
    pub fn hardware_monitor(&self) -> Option<Arc<dyn HardwareMonitor>> {
        self.shared.hardware_monitor.read_recovered().clone()
    }

    /// Registers a family's agent with a priority; higher runs first in a frame.
    ///
    /// The boot calls it for each family (`register_agent!`). The agent runs
    /// while its family is on ([`Activation`](khora_core::agent::Activation)).
    pub fn register_agent(&self, agent: Arc<std::sync::Mutex<dyn Agent>>, priority: f32) {
        let mut registry = self.shared.registry.lock_recovered();
        registry.register(agent, priority);
    }

    /// Returns the agent registry for use by the Scheduler.
    pub fn agent_registry(&self) -> &Arc<Mutex<AgentRegistry>> {
        &self.shared.registry
    }

    /// Returns a sender handle to submit events to the DCC.
    pub fn event_sender(&self) -> Sender<TelemetryEvent> {
        self.event_tx.clone()
    }

    /// Returns the current context.
    pub fn get_context(&self) -> DccContext {
        self.shared.context.read_recovered().clone()
    }

    /// Returns a shared handle to the live context, read without a clone.
    pub fn context_handle(&self) -> Arc<std::sync::RwLock<DccContext>> {
        Arc::clone(&self.shared.context)
    }

    /// Returns the number of registered agents.
    pub fn agent_count(&self) -> usize {
        self.shared.registry.lock().map(|r| r.len()).unwrap_or(0)
    }
}

impl Drop for DccService {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests;
