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

//! The clocks of a frame, given its start: the real delta, the game's ticks, and the
//! sub-steps each fixed agent is owed.

use crate::scheduler::clocks::{FrameClocks, FrameTime};
use crate::scheduler::sim_steps::MAX_SIM_STEPS;
use crate::scheduler::MAX_FRAME_DELTA_SECONDS;
use khora_core::agent::gorna::AgentId;
use khora_core::time::DEFAULT_FIXED_DELTA_SECONDS;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

/// The game's tick, in seconds.
const TICK: f32 = DEFAULT_FIXED_DELTA_SECONDS;

/// A frame's length holding one tick, and little enough more that ten hold ten.
const ONE_TICK: Duration = Duration::from_micros(16_700);

/// An agent stepping once a tick.
const EACH_TICK: (AgentId, f32) = (AgentId::new("each tick"), TICK);

/// An agent stepping twice a tick.
const TWICE_A_TICK: (AgentId, f32) = (AgentId::new("twice a tick"), TICK / 2.0);

/// An agent stepping once every two ticks.
const EVERY_OTHER_TICK: (AgentId, f32) = (AgentId::new("every other tick"), TICK * 2.0);

/// Clocks, and the start of their last frame.
struct Frames {
    clocks: FrameClocks,
    now: Instant,
}

impl Frames {
    /// Clocks past their first frame, which ran one tick at full speed.
    fn started(fixed_steps: &[(AgentId, f32)]) -> Self {
        let now = Instant::now();
        let mut clocks = FrameClocks::default();
        clocks.advance(now, 1.0, fixed_steps);
        Self { clocks, now }
    }

    /// Advances to a frame starting `length` after the previous one.
    fn after(&mut self, length: Duration, scale: f32, fixed_steps: &[(AgentId, f32)]) -> FrameTime {
        self.now += length;
        self.clocks.advance(self.now, scale, fixed_steps)
    }

    /// How many rounds `agent` is owed this frame.
    fn owed(&self, (agent, _): (AgentId, f32)) -> usize {
        (0..100)
            .filter(|&round| self.clocks.owes(agent, round))
            .count()
    }

    /// The fixed agents owed nothing this frame.
    fn owed_nothing(&self) -> BTreeSet<AgentId> {
        self.clocks.owed_nothing().collect()
    }
}

/// **The first frame is one tick, with no real time.** No earlier start to measure
/// from: exactly one tick is simulated, nothing is carried over, and the next frame
/// measures from this one.
#[test]
fn the_first_frame_is_one_tick_with_no_real_time() {
    let now = Instant::now();
    let mut clocks = FrameClocks::default();

    let first = clocks.advance(now, 1.0, &[]);

    assert_eq!(
        first,
        FrameTime {
            delta: TICK,
            real: 0.0,
            ticks: 1,
            alpha: 0.0,
            rounds: None,
        }
    );
    assert_eq!(clocks.last_frame, Some(now));
}

/// **A long frame is capped, then scaled; its real time is neither.** One second at
/// half speed simulates half the cap, not the cap; at double speed, twice the cap. The
/// ticks stay within their own cap.
#[test]
fn a_long_frame_is_capped_then_scaled_and_its_real_time_is_neither() {
    for scale in [0.5, 2.0] {
        let mut frames = Frames::started(&[]);

        let long = frames.after(Duration::from_secs(1), scale, &[]);

        assert_eq!(long.delta, MAX_FRAME_DELTA_SECONDS * scale, "at {scale}");
        assert_eq!(long.real, 1.0, "at {scale}");
        assert_eq!(long.ticks, MAX_SIM_STEPS, "at {scale}");
    }
}

/// **The time short of a tick is carried to the next frame.** Two frames of three
/// quarters of a tick: the first ticks nothing and renders three quarters of the way,
/// the second ticks once and renders half way.
#[test]
fn the_time_short_of_a_tick_is_carried_to_the_next_frame() {
    let mut frames = Frames::started(&[]);
    let length = Duration::from_micros(12_500);

    let short = frames.after(length, 1.0, &[]);
    let next = frames.after(length, 1.0, &[]);

    assert_eq!((short.ticks, next.ticks), (0, 1), "{short:?} then {next:?}");
    assert!((short.alpha - 0.75).abs() < 1e-3, "{short:?}");
    assert!((next.alpha - 0.5).abs() < 1e-3, "{next:?}");
}

/// **A stopped world ticks nothing and keeps every fixed clock.** An agent stepping
/// every other tick has one tick on its clock. A second passes with the world stopped:
/// it owes nothing and loses nothing, so the first tick after makes its step due, and
/// the time spent stopped is not simulated.
#[test]
fn a_stopped_world_ticks_nothing_and_keeps_every_fixed_clock() {
    let fixed = [EVERY_OTHER_TICK];
    let mut frames = Frames::started(&fixed);
    assert_eq!(frames.owed(EVERY_OTHER_TICK), 0, "one tick is half a step");

    let stopped = frames.after(Duration::from_secs(1), 0.0, &fixed);

    assert_eq!(stopped.delta, 0.0);
    assert_eq!(stopped.real, 1.0, "the wall clock does not stop");
    assert_eq!(stopped.ticks, 0);
    assert_eq!(stopped.rounds, Some(0));
    assert_eq!(frames.owed(EVERY_OTHER_TICK), 0);

    let resumed = frames.after(ONE_TICK, 1.0, &fixed);

    assert_eq!(resumed.delta, ONE_TICK.as_secs_f32());
    assert_eq!(resumed.ticks, 1);
    assert_eq!(
        frames.owed(EVERY_OTHER_TICK),
        1,
        "the tick before the stop still counts"
    );
}

/// **Each fixed agent cuts the same ticked time at its own step.** Of agents stepping
/// twice a tick, once a tick and every other tick, the rounds are the most any is owed,
/// each is owed the rounds below its own count alone, and over six ticks each steps
/// through all six.
#[test]
fn each_fixed_agent_cuts_the_same_ticked_time_at_its_own_step() {
    let fixed = [EVERY_OTHER_TICK, TWICE_A_TICK, EACH_TICK];
    let mut clocks = FrameClocks::default();
    let now = Instant::now();

    let first = clocks.advance(now, 1.0, &fixed);

    assert_eq!(first.rounds, Some(2), "the most any agent is owed");
    let owes = |(agent, _): (AgentId, f32)| [0, 1, 2].map(|round| clocks.owes(agent, round));
    assert_eq!(owes(TWICE_A_TICK), [true, true, false]);
    assert_eq!(owes(EACH_TICK), [true, false, false]);
    assert_eq!(owes(EVERY_OTHER_TICK), [false, false, false]);
    assert!(
        !clocks.owes(AgentId::new("not fixed"), 0),
        "an agent with no fixed step is owed no round"
    );

    let mut frames = Frames { clocks, now };
    assert_eq!(frames.owed_nothing(), BTreeSet::from([EVERY_OTHER_TICK.0]));
    let mut steps = fixed.map(|agent| frames.owed(agent));
    for _ in 1..6 {
        assert_eq!(frames.after(ONE_TICK, 1.0, &fixed).ticks, 1);
        for (steps, agent) in steps.iter_mut().zip(fixed) {
            *steps += frames.owed(agent);
        }
    }
    assert_eq!(steps, [3, 12, 6], "six ticks, cut at each agent's step");
}

/// **A frame with no tick owes nothing, and names its fixed agents.** A millisecond
/// after a frame that owed every agent a step, no tick passes: each agent is named as
/// owed nothing, though the frame does have fixed agents.
#[test]
fn a_frame_with_no_tick_owes_nothing_and_names_its_fixed_agents() {
    let fixed = [EACH_TICK, TWICE_A_TICK];
    let mut frames = Frames::started(&fixed);
    assert_eq!(frames.owed_nothing(), BTreeSet::new(), "each was owed one");

    let short = frames.after(Duration::from_millis(1), 1.0, &fixed);

    assert_eq!(short.ticks, 0);
    assert_eq!(short.rounds, Some(0));
    assert_eq!(fixed.map(|agent| frames.owed(agent)), [0, 0]);
    assert_eq!(
        frames.owed_nothing(),
        BTreeSet::from(fixed.map(|(id, _)| id))
    );
}

/// **An agent that stops being fixed loses its clock.** With one tick on its clock, an
/// agent stepping every other tick is not fixed for one frame, whether that frame ticks
/// or not: it is owed nothing and not named, and once fixed again it starts from zero,
/// so one more tick does not make its step due.
#[test]
fn an_agent_that_stops_being_fixed_loses_its_clock() {
    for scale in [1.0, 0.0] {
        let mut frames = Frames::started(&[EVERY_OTHER_TICK, EACH_TICK]);

        let without = frames.after(ONE_TICK, scale, &[EACH_TICK]);

        assert_eq!(without.rounds, Some(without.ticks), "at {scale}");
        assert_eq!(frames.owed(EVERY_OTHER_TICK), 0, "at {scale}");
        assert!(
            !frames.owed_nothing().contains(&EVERY_OTHER_TICK.0),
            "it is not a fixed agent of the frame, at {scale}"
        );

        let again = [EVERY_OTHER_TICK, EACH_TICK];
        frames.after(ONE_TICK, 1.0, &again);
        assert_eq!(frames.owed(EVERY_OTHER_TICK), 0, "one tick, at {scale}");
        frames.after(ONE_TICK, 1.0, &again);
        assert_eq!(frames.owed(EVERY_OTHER_TICK), 1, "two ticks, at {scale}");
    }
}

/// **With no fixed agent, a frame has no rounds.** The ticks pass all the same, and no
/// agent is named as owed nothing, even right after a frame that had a fixed agent.
#[test]
fn a_frame_with_no_fixed_agent_has_no_rounds() {
    let mut frames = Frames::started(&[EACH_TICK]);

    let time = frames.after(ONE_TICK, 1.0, &[]);

    assert_eq!(time.ticks, 1);
    assert_eq!(time.rounds, None);
    assert_eq!(frames.owed(EACH_TICK), 0);
    assert_eq!(frames.owed_nothing(), BTreeSet::new());
}

/// **A frame starting before the last one passes no time, and the next measures from
/// it.** The start given goes back a second: nothing is simulated, no wall-clock time
/// passes, no agent is owed a step; a tick after that start, one tick passes.
#[test]
fn a_frame_starting_before_the_last_one_passes_no_time() {
    let fixed = [EACH_TICK];
    let mut frames = Frames::started(&fixed);
    frames.after(Duration::from_secs(1), 0.0, &fixed);

    frames.now -= Duration::from_secs(1);
    let back = frames.after(Duration::ZERO, 1.0, &fixed);

    assert_eq!((back.delta, back.real, back.ticks), (0.0, 0.0, 0));
    assert_eq!(back.rounds, Some(0));

    let next = frames.after(ONE_TICK, 1.0, &fixed);
    assert_eq!(next.real, ONE_TICK.as_secs_f64());
    assert_eq!((next.ticks, next.rounds), (1, Some(1)));
}
