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

//! What a simulation measures of its run.

use std::time::Duration;

use super::simulation::setpoint;
use super::{SimDecision, SimFrame, SimMetrics};

/// How long the governor is given to answer a change of load.
const LOAD_STEP_ANSWER: Duration = Duration::from_millis(500);

/// The weight of an `Important` agent, as the arbiter weighs it.
const WEIGHT: f64 = 0.75;

/// The record of a simulated run, which nothing in the run reads back.
#[derive(Debug, Default)]
pub(super) struct SimLog {
    /// The governor's decisions, in order.
    pub(super) decisions: Vec<SimDecision>,
    /// When a load stepped.
    pub(super) load_steps: Vec<Duration>,
    /// Every frame, in order.
    pub(super) frames: Vec<SimFrame>,
    /// Each row change: when, and which agent.
    pub(super) switches: Vec<(Duration, usize)>,
    /// The margin each round was planned with.
    pub(super) margins: Vec<Duration>,
    /// How long each round took to decide, on the wall clock.
    decision_times: Vec<Duration>,
    /// How many plans the shield refused.
    refusals: usize,
    /// The weighed quality of the rows run, summed.
    quality: f64,
    /// The relative error of the predictions, summed, and how many were summed.
    error: (f64, u64),
}

impl SimLog {
    /// Records a round of the arbiter that `took` that long and `refused` that many plans.
    pub(super) fn round(&mut self, took: Duration, refused: usize) {
        self.decision_times.push(took);
        self.refusals += refused;
    }

    /// Records a row's run: its `quality`, the seconds `predicted` for it, and what it took.
    ///
    /// A run that took no time counts in no prediction error.
    pub(super) fn row_ran(&mut self, quality: f32, predicted: f64, truth: Duration) {
        self.quality += WEIGHT * f64::from(quality);
        if !truth.is_zero() {
            let truth = truth.as_secs_f64();
            self.error.0 += (predicted - truth).abs() / truth;
            self.error.1 += 1;
        }
    }

    /// Returns what the run measures once `clock` of frame time has elapsed.
    pub(super) fn metrics(&self, clock: Duration) -> SimMetrics {
        let frames = self.frames.len() as u64;
        let minutes = clock.as_secs_f64() / 60.0;
        let decided = self.decision_times.len();
        SimMetrics {
            frames,
            frames_over: (self.frames.iter())
                .filter(|frame| frame.time > setpoint())
                .count() as u64,
            frames_over_steady: (self.frames.iter())
                .filter(|frame| frame.time > setpoint())
                .filter(|frame| {
                    self.decisions
                        .first()
                        .is_some_and(|first| frame.at >= first.at)
                })
                .filter(|frame| {
                    !(self.load_steps.iter()).any(|changed| {
                        frame.at >= *changed && frame.at < *changed + LOAD_STEP_ANSWER
                    })
                })
                .count() as u64,
            worst_frame: (self.frames.iter())
                .map(|frame| frame.time)
                .max()
                .unwrap_or_default(),
            quality_mean: if frames == 0 {
                0.0
            } else {
                self.quality / frames as f64
            },
            row_changes_per_minute: if minutes > 0.0 {
                self.switches.len() as f64 / minutes
            } else {
                0.0
            },
            prediction_error: if self.error.1 == 0 {
                0.0
            } else {
                self.error.0 / self.error.1 as f64
            },
            decision_time_mean: (self.decision_times.iter())
                .sum::<Duration>()
                .checked_div(decided as u32)
                .unwrap_or_default(),
            decision_time_max: (self.decision_times.iter())
                .copied()
                .max()
                .unwrap_or_default(),
            refusals: self.refusals,
            decisions: decided,
        }
    }
}
