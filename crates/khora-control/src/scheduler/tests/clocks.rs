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

//! **The real clock runs on the wall clock.** `Time::real_seconds` advances by
//! the time between two frame starts, neither scaled by the simulation's
//! speed nor cut at the frame's cap, and keeps advancing while the
//! simulation is stopped.

use crate::agent_registry::AgentRegistry;
use crate::scheduler::*;
use khora_core::time::{SharedTime, Time, DEFAULT_FIXED_DELTA_SECONDS};
use khora_core::Runtime;
use khora_data::ecs::World;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// A scheduler with no agent, a world, and a runtime holding a clock at `scale`.
struct Clocked {
    scheduler: ExecutionScheduler,
    world: World,
    runtime: Arc<Runtime>,
    time: SharedTime,
}

impl Clocked {
    fn new(scale: f32) -> Self {
        let mut clock = Time::default();
        clock.set_scale(scale);
        let time: SharedTime = Arc::new(RwLock::new(clock));
        let mut runtime = Runtime::new();
        runtime.resources.insert(Arc::clone(&time));
        let mut rig = Self {
            scheduler: ExecutionScheduler::from_registry(Arc::new(
                Mutex::new(AgentRegistry::new()),
            )),
            world: World::new(),
            runtime: Arc::new(runtime),
            time,
        };
        // The first frame has no previous start to measure from.
        rig.scheduler
            .run_frame(&mut rig.world, Arc::clone(&rig.runtime));
        rig
    }

    /// Runs one frame starting at least `seconds` of wall clock after the
    /// previous one; returns the frame's `Time`.
    fn frame_of(&mut self, seconds: f64) -> Time {
        self.scheduler.clocks.last_frame = Some(Instant::now() - Duration::from_secs_f64(seconds));
        self.scheduler
            .run_frame(&mut self.world, Arc::clone(&self.runtime));
        *self.time.read().expect("the clock lock")
    }

    fn now(&self) -> Time {
        *self.time.read().expect("the clock lock")
    }
}

/// **A paused game's real clock keeps running, uncut.** Half a second
/// between two frame starts with the simulation stopped: no simulated time
/// passes, and the real clock advances the whole half second, past the
/// frame's cap of a quarter second.
#[test]
fn real_seconds_advance_while_paused_and_are_not_clamped() {
    let mut rig = Clocked::new(0.0);
    let before = rig.now().real_seconds();

    let time = rig.frame_of(0.5);

    assert_eq!(
        time.delta_seconds, 0.0,
        "the premise: the simulation is stopped"
    );
    let advanced = time.real_seconds() - before;
    assert!(
        (0.5..1.5).contains(&advanced),
        "a paused frame of half a second advances the real clock by it, uncut: {advanced} s"
    );
}

/// **The real clock is not scaled.** A tenth of a second in slow motion at a
/// quarter speed: the simulated delta is a quarter of it, the real clock
/// advances the whole tenth.
#[test]
fn real_seconds_are_not_scaled() {
    let mut rig = Clocked::new(0.25);
    let before = rig.now().real_seconds();

    let time = rig.frame_of(0.1);

    assert!(
        time.delta_seconds < 0.05,
        "the premise: the simulated delta is scaled down: {} s",
        time.delta_seconds
    );
    let advanced = time.real_seconds() - before;
    assert!(
        (0.1..1.1).contains(&advanced),
        "a tenth of a second at quarter speed advances the real clock by a tenth: {advanced} s"
    );
}

/// **Each frame publishes the game's tick and counts itself.** A host put half a second as
/// the fixed tick and 41 as the frame: the next frames say the game's tick, and 42 then 43.
#[test]
fn each_frame_publishes_the_games_tick_and_counts_itself() {
    let mut rig = Clocked::new(1.0);
    {
        let mut time = rig.time.write().expect("the clock lock");
        time.fixed_delta_seconds = 0.5;
        time.frame = 41;
    }

    for frame in [42, 43] {
        let time = rig.frame_of(0.01);
        assert_eq!(time.fixed_delta_seconds, DEFAULT_FIXED_DELTA_SECONDS);
        assert_eq!(time.frame, frame);
    }
}
