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

//! The frame's clocks: the real delta, the game's fixed ticks, the fixed
//! agents' sub-clocks, and the `Time` published for the frame.

use super::sim_steps::{compute_sim_steps, compute_sub_steps, MAX_SIM_STEPS};
use super::{simulation_scale, ExecutionScheduler, MAX_FRAME_DELTA_SECONDS};
use khora_core::agent::gorna::AgentId;
use khora_core::Runtime;
use std::collections::HashMap;
use std::time::Instant;

/// The clocks a frame advances: the real one, the game's, and each fixed agent's.
///
/// They read no wall clock: each frame gives its start. See the book:
/// concepts/the-frame.md, "Fixed-timestep simulation and render interpolation".
#[derive(Debug, Default)]
pub(super) struct FrameClocks {
    /// The start of the previous frame; `None` before the first.
    pub(super) last_frame: Option<Instant>,
    /// Simulated seconds left once whole ticks are consumed.
    carried: f32,
    /// The clock of every agent running at a fixed step.
    fixed: HashMap<AgentId, FixedClock>,
}

impl FrameClocks {
    /// Advances the clocks to a frame starting at `now`, the world running at `scale`.
    ///
    /// `fixed_steps` holds each fixed agent with its step in seconds: an agent absent from
    /// it loses its clock.
    pub(super) fn advance(
        &mut self,
        now: Instant,
        scale: f32,
        fixed_steps: &[(AgentId, f32)],
    ) -> FrameTime {
        let tick = khora_core::time::DEFAULT_FIXED_DELTA_SECONDS;
        let since = (self.last_frame.replace(now)).map(|last| now.duration_since(last));
        // The first frame has no history: it advances by exactly one tick.
        // Scaled once, here, never per agent. See the book:
        // concepts/the-frame.md, "The simulation clock".
        let delta = since
            .map_or(tick, |since| since.as_secs_f32())
            .min(MAX_FRAME_DELTA_SECONDS)
            * scale;

        // The game's clock: whole ticks, capped, on the scaled clock — no tick
        // while paused. What a script's `FixedUpdate` is called for, whether or
        // not any agent sub-steps.
        let ticks = compute_sim_steps(self.carried, delta, tick, MAX_SIM_STEPS);
        self.carried = ticks.new_accumulator;

        // The fixed agents' clocks: exactly the time the ticks advanced, each
        // cut at its agent's own step. A frame with no tick carries the same
        // time over and owes nothing.
        (self.fixed).retain(|id, _| fixed_steps.iter().any(|(fixed, _)| fixed == id));
        let advanced = ticks.steps as f32 * tick;
        for &(id, step) in fixed_steps {
            let clock = self.fixed.entry(id).or_default();
            clock.due = 0;
            if ticks.steps > 0 {
                let cut = compute_sub_steps(clock.carried, advanced, step);
                (clock.carried, clock.due) = (cut.new_accumulator, cut.steps);
            }
        }

        FrameTime {
            delta,
            real: since.map_or(0.0, |since| since.as_secs_f64()),
            ticks: ticks.steps,
            alpha: ticks.alpha,
            rounds: self.fixed.values().map(|clock| clock.due).max(),
        }
    }

    /// Returns whether `agent` is owed more than `round` sub-steps this frame.
    pub(super) fn owes(&self, agent: AgentId, round: u32) -> bool {
        (self.fixed.get(&agent)).is_some_and(|clock| clock.due > round)
    }

    /// Returns the fixed agents owed no sub-step this frame, in no order.
    pub(super) fn owed_nothing(&self) -> impl Iterator<Item = AgentId> + '_ {
        (self.fixed.iter())
            .filter(|(_, clock)| clock.due == 0)
            .map(|(id, _)| *id)
    }
}

/// A fixed agent's clock.
#[derive(Debug, Default)]
struct FixedClock {
    /// The ticked time, in seconds, the agent has not stepped through yet.
    carried: f32,
    /// The sub-steps it is owed this frame.
    due: u32,
}

/// What one frame advances the clocks by.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct FrameTime {
    /// The simulated seconds, capped then scaled.
    pub(super) delta: f32,
    /// The wall-clock seconds, neither capped nor scaled.
    pub(super) real: f64,
    /// The game's fixed ticks.
    pub(super) ticks: u32,
    /// How far the render is between two ticks, in `[0, 1)`.
    pub(super) alpha: f32,
    /// The most sub-steps any fixed agent is owed; `None` when no agent runs at a fixed step.
    pub(super) rounds: Option<u32>,
}

impl ExecutionScheduler {
    /// Advances the clocks to the frame starting at `now`, and publishes its `Time`.
    ///
    /// Returns the most sub-steps any fixed agent is owed this frame, or `None` when no
    /// place holds a fixed step.
    pub(super) fn advance_clocks(&mut self, now: Instant, runtime: &Runtime) -> Option<u32> {
        let fixed_steps = self.declared_fixed_steps();
        let scale = simulation_scale(runtime);
        let frame = self.clocks.advance(now, scale, &fixed_steps);
        // Read by the Flows and by the game's code.
        publish_time(runtime, &frame);
        frame.rounds
    }

    /// Returns each agent of a family on whose place runs at a fixed step, with the step in
    /// seconds.
    ///
    /// Read from the place each frame, so a changed step takes effect next frame. An agent
    /// whose family is off keeps no clock: it owes nothing for the time it sat out.
    fn declared_fixed_steps(&self) -> Vec<(AgentId, f32)> {
        (self.roster.met().iter())
            .filter_map(|(_, known)| Some((known.id, known.fixed_step()?.as_secs_f32())))
            .collect()
    }
}

/// Writes the `frame`'s [`Time`](khora_core::time::Time) into the runtime's `SharedTime`, when
/// it holds one.
fn publish_time(runtime: &Runtime, frame: &FrameTime) {
    let Some(shared) = runtime.resources.get::<khora_core::time::SharedTime>() else {
        return;
    };
    if let Ok(mut time) = shared.write() {
        time.delta_seconds = frame.delta;
        time.fixed_delta_seconds = khora_core::time::DEFAULT_FIXED_DELTA_SECONDS;
        time.fixed_steps = frame.ticks;
        time.interpolation_alpha = frame.alpha;
        time.frame = time.frame.wrapping_add(1);
        time.advance_real_seconds(frame.real);
    }
}
