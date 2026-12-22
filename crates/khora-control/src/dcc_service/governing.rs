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

use khora_core::agent::gorna::protocol::Trigger;
use khora_core::lane::cost::{Device, PerDevice};
use khora_core::telemetry::MetricId;

use super::decision_loop::DecisionLoop;
use super::FRAME_TIME_MIN_SAMPLES;
use crate::analysis::AnalysisReport;
use crate::dcc_context::{safety_ceiling, DccContext};
use crate::frame_target::PaceReading;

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
            if let Some(kept) = self.governor.observe_busy(frame, setpoint) {
                self.arbitrator.planner_mut().observe_frame(kept, setpoint);
            }
        }
        let frame_time_id = MetricId::new("frame", "critical_ms");
        // A replay lends what was recorded, whatever the multiplier:
        // the governor decides nothing on frames run under it.
        let replaying = self.next_replayed().is_some();
        if self.replayed && !replaying {
            // Run out or stopped: the frames run under the trace say nothing
            // of the engine as it is now, and a live epoch opens for it,
            // whatever the trace lent last.
            self.change_unlent = true;
            self.epochs.raise(Trigger::Refresh);
        }
        self.replayed = replaying;
        if !self.change_unlent
            && !replaying
            && self.store.get_sample_count(&frame_time_id) >= FRAME_TIME_MIN_SAMPLES
        {
            let no_lever = (self.arbitrator)
                .in_force()
                .is_some_and(|allocation| !allocation.lever);
            // A pace that changes moves the setpoint at the next tick; until
            // an epoch lends it, the governor decides nothing either.
            if self.keep_pace(frames, no_lever) {
                return self.publish_multiplier(ctx_copy, frames.len());
            }
            if let Some(next) = self.governor.decide(setpoint, no_lever) {
                self.change_unlent = true;
                report.alerts.push(format!(
                    "Governor: budget multiplier → {next:.2} ({} frames this tick)",
                    frames.len()
                ));
            }
        }
        self.publish_multiplier(ctx_copy, frames.len())
    }

    /// Lets the machine's pace read the tick's frames; returns whether it changed.
    ///
    /// See the book: concepts/arbiter.md, "The machine's pace".
    fn keep_pace(&mut self, frames: &[PerDevice<Option<Duration>>], no_lever: bool) -> bool {
        let Some(cadence) = self.cadence else {
            return false;
        };
        self.pace.observe(PaceReading {
            cadence,
            estimate: self.governor.settled_estimate(),
            busy: self.governor.settled_busy(),
            lever: !no_lever && self.governor.can_lower(),
            least: self.arbitrator.least_path(),
            planned: self.arbitrator.planned_path(),
            elapsed: frames.iter().map(longest).sum(),
        })
    }

    /// Publishes the governor's multiplier under the safety ceiling, and returns it.
    ///
    /// `frames` is how many were reported this tick, for the log.
    fn publish_multiplier(&self, ctx_copy: &mut DccContext, frames: usize) -> f32 {
        let multiplier = self.governor.multiplier().min(safety_ceiling(ctx_copy));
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
