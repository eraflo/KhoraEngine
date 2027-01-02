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

//! The part of a tick that decides how much of the frame is lent: the frame
//! governor's multiplier and the machine's pace.

use std::time::Duration;

use khora_core::agent::gorna::protocol::{Epoch, Trigger};
use khora_core::lane::cost::{Device, PerDevice};
use khora_core::telemetry::MetricId;

use super::decision_loop::DecisionLoop;
use super::{FRAME_TIME_MIN_SAMPLES, MULTIPLIER_EPSILON};
use crate::analysis::AnalysisReport;
use crate::dcc_context::{safety_ceiling, DccContext, HardwareState};
use crate::frame_target::{display, Cadence, FrameTarget, MachinePace, PaceReading};
use crate::governor::{FrameGovernor, GovernorConfig};

/// How much of the frame is lent: the governor's multiplier and the machine's pace.
///
/// Nothing is decided again until an epoch lent the last change.
pub(super) struct Governing {
    /// Drives the global budget multiplier from the frames' critical paths, so
    /// the frame settles under its setpoint.
    governor: FrameGovernor,
    /// The periods of the display the machine needs for one frame.
    pace: MachinePace,
    /// The cadence in force; `None` before the first tick.
    cadence: Option<Cadence>,
    /// Whether the last change of the multiplier or the cadence still waits for an epoch.
    unlent: bool,
    /// The epoch that lent the last change.
    lent_from: Epoch,
    /// The multiplier in effect when budgets were last issued.
    issued: Option<f32>,
    /// Whether the last tick ran under a replay.
    replaying: bool,
}

impl Governing {
    /// Creates the governor of `config` and a pace of one period, nothing waiting for an epoch.
    pub(super) fn new(config: GovernorConfig) -> Self {
        let hold = Duration::try_from_secs_f32(config.memory_seconds.max(0.0));
        Self {
            governor: FrameGovernor::new(config),
            pace: MachinePace::new(config.headroom, hold.unwrap_or(Duration::MAX)),
            cadence: None,
            unlent: false,
            lent_from: Epoch::default(),
            issued: None,
            replaying: false,
        }
    }

    /// Returns the cadence to aim for, and whether it changed (never on the first call).
    ///
    /// A change waits for an epoch.
    pub(super) fn aim(&mut self, hardware: &HardwareState, target: FrameTarget) -> (Cadence, bool) {
        let machine = self.pace.periods_of(display(hardware).1);
        let cadence = Cadence::of(hardware, target, machine);
        let changed = self.cadence.is_some_and(|before| before != cadence);
        self.cadence = Some(cadence);
        self.unlent |= changed;
        (cadence, changed)
    }

    /// Returns whether a frame of `epoch` ran under the last change, or names no epoch.
    pub(super) fn counts(&self, epoch: Epoch) -> bool {
        epoch == Epoch::default() || epoch >= self.lent_from
    }

    /// Observes the time one `frame` kept each device busy; returns the sample kept of it, if any.
    pub(super) fn observe(
        &mut self,
        frame: &PerDevice<Option<Duration>>,
        setpoint: Duration,
    ) -> Option<Duration> {
        self.governor.observe_busy(frame, setpoint)
    }

    /// Records whether a replay runs; returns whether one just ended.
    ///
    /// The change it hid then waits for an epoch.
    pub(super) fn follow_replay(&mut self, replaying: bool) -> bool {
        let ended = self.replaying && !replaying;
        self.replaying = replaying;
        self.unlent |= ended;
        ended
    }

    /// Decides on the tick's `frames`; returns the new multiplier, `None` when it does not move.
    ///
    /// Nothing moves under a replay, before an epoch lent the last change, or
    /// when the pace changed instead.
    pub(super) fn decide(
        &mut self,
        frames: &[PerDevice<Option<Duration>>],
        round: &LastPaths,
        setpoint: Duration,
    ) -> Option<f32> {
        if self.unlent || self.replaying || self.keep_pace(frames, round) {
            return None;
        }
        let next = self.governor.decide(setpoint, !round.lever);
        self.unlent |= next.is_some();
        next
    }

    /// Returns the governor's multiplier, before any safety ceiling.
    pub(super) fn multiplier(&self) -> f32 {
        self.governor.multiplier()
    }

    /// Returns whether `multiplier` moved from the one last issued; `false` before any epoch.
    pub(super) fn moved_from_issued(&self, multiplier: f32) -> bool {
        self.issued
            .is_some_and(|issued| (multiplier - issued).abs() > MULTIPLIER_EPSILON)
    }

    /// Records the `multiplier` budgets were issued at.
    pub(super) fn issued(&mut self, multiplier: f32) {
        self.issued = Some(multiplier);
    }

    /// Records that `epoch` lent the change that waited, if any did.
    pub(super) fn lent_by(&mut self, epoch: Epoch) {
        if self.unlent {
            self.unlent = false;
            self.governor.lent();
            self.lent_from = epoch;
        }
    }

    /// Records that there is no agent to lend to: a change waits for nothing.
    pub(super) fn no_agent(&mut self) {
        if self.unlent {
            self.unlent = false;
            self.governor.lent();
        }
    }

    /// Returns the least the governor may lend of a frame one `period` shorter; `None` at one period.
    pub(super) fn least_target(&self, period: Duration) -> Option<Duration> {
        (self.pace.shorter_frame(period)).map(|frame| self.governor.least_of(frame))
    }

    /// Lets the machine's pace read the tick's frames; returns whether it changed.
    ///
    /// A pace that changes moves the setpoint at the next tick. See the book:
    /// concepts/arbiter.md, "The machine's pace".
    fn keep_pace(&mut self, frames: &[PerDevice<Option<Duration>>], round: &LastPaths) -> bool {
        let Some(cadence) = self.cadence else {
            return false;
        };
        self.pace.observe(PaceReading {
            cadence,
            estimate: self.governor.settled_estimate(),
            busy: self.governor.settled_busy(),
            lever: round.lever && self.governor.can_lower(),
            least: round.least,
            planned: round.planned,
            elapsed: frames.iter().map(longest).sum(),
        })
    }
}

/// What the last round says of the frame.
pub(super) struct LastPaths {
    /// Whether some agent runs above its floor; `true` before any round.
    pub(super) lever: bool,
    /// The critical path at the least target, if one was asked.
    pub(super) least: Option<PerDevice<Duration>>,
    /// The critical path of the rows planned.
    pub(super) planned: Option<PerDevice<Duration>>,
}

impl DecisionLoop {
    /// Feeds the tick's frames to the governor, lets it decide, and publishes
    /// the budget multiplier; returns the multiplier.
    ///
    /// The governor decides only on frames its last change reached, and never
    /// lowers with every agent at its floor; the safety ceiling caps what is
    /// published. See the book: concepts/arbiter.md, "The cost model and the
    /// frame governor".
    pub(super) fn govern(
        &mut self,
        frames: &[PerDevice<Option<Duration>>],
        report: &mut AnalysisReport,
        ctx_copy: &mut DccContext,
    ) -> f32 {
        let setpoint = ctx_copy.setpoint;
        // The planner reads its margin from the samples the governor
        // keeps: no hitch, a load frame bounded.
        for frame in frames {
            if let Some(kept) = self.governing.observe(frame, setpoint) {
                self.arbitrator.planner_mut().observe_frame(kept, setpoint);
            }
        }
        // A replay lends what was recorded, whatever the multiplier. Once it
        // ran out or was stopped, the frames run under it say nothing of the
        // engine as it is now: a live epoch opens, whatever the trace lent last.
        if self.governing.follow_replay(self.shared.is_replaying()) {
            self.epochs.raise(Trigger::Refresh);
        }
        let frame_time_id = MetricId::new("frame", "critical_ms");
        if self.measured.store.get_sample_count(&frame_time_id) >= FRAME_TIME_MIN_SAMPLES {
            let in_force = self.arbitrator.decision();
            let round = LastPaths {
                lever: in_force.is_none_or(|decision| decision.allocation.lever),
                least: self.arbitrator.least_path(),
                planned: self.arbitrator.planned_path(),
            };
            if let Some(next) = self.governing.decide(frames, &round, setpoint) {
                report.alerts.push(format!(
                    "Governor: budget multiplier → {next:.2} ({} frames this tick)",
                    frames.len()
                ));
            }
        }
        self.publish_multiplier(ctx_copy, frames.len())
    }

    /// Publishes the governor's multiplier under the safety ceiling, and returns it.
    ///
    /// `frames` is how many were reported this tick, for the log.
    fn publish_multiplier(&self, ctx_copy: &mut DccContext, frames: usize) -> f32 {
        let multiplier = (self.governing.multiplier()).min(safety_ceiling(ctx_copy));
        ctx_copy.global_budget_multiplier = multiplier;
        if let Ok(mut ctx) = self.shared.context.write() {
            ctx.global_budget_multiplier = multiplier;
        }
        log::debug!(
            "DCC governor: multiplier={:.3} (setpoint={:.2}ms, {} frames this tick)",
            multiplier,
            ctx_copy.setpoint.as_secs_f64() * 1_000.0,
            frames
        );
        multiplier
    }
}

/// Returns a frame's critical path: the longest time it kept a device `busy`.
fn longest(busy: &PerDevice<Option<Duration>>) -> Duration {
    (Device::ALL.into_iter())
        .filter_map(|device| device.get(busy))
        .max()
        .unwrap_or_default()
}
