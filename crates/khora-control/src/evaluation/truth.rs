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

//! What the simulated work truly takes.

use std::time::Duration;

/// The shortest frame.
const MIN_FRAME: Duration = Duration::from_micros(1);

/// The true times of a simulated run, their noise drawn from a seed.
#[derive(Debug)]
pub(super) struct Truth {
    /// The frame's time outside every agent.
    host: Duration,
    /// How much a true cost varies from one draw to the next, relative.
    noise: f64,
    /// The noise's generator.
    random: u64,
    /// How long the next frame lasts, whatever its work.
    hitch: Option<Duration>,
}

impl Truth {
    /// Creates the truth of a run whose host part is `host`, its noise drawn from `seed`.
    ///
    /// It has no noise until [`set_noise`](Self::set_noise).
    pub(super) fn new(host: Duration, seed: u64) -> Self {
        Self {
            host,
            noise: 0.0,
            random: scramble(seed),
            hitch: None,
        }
    }

    /// Sets the frame's time outside every agent.
    pub(super) fn set_host(&mut self, host: Duration) {
        self.host = host;
    }

    /// Sets how far a draw goes from its mean, relative; a negative `noise` is none.
    pub(super) fn set_noise(&mut self, noise: f64) {
        self.noise = noise.max(0.0);
    }

    /// Makes the next frame last `frame`.
    pub(super) fn hitch(&mut self, frame: Duration) {
        self.hitch = Some(frame);
    }

    /// Draws what work of `mean` seconds takes: within the noise of it, never below zero.
    ///
    /// Each draw advances the generator, with or without noise.
    pub(super) fn draw(&mut self, mean: f64) -> Duration {
        let drawn = mean * (1.0 + self.noise * uniform(&mut self.random));
        Duration::from_secs_f64(drawn.max(0.0))
    }

    /// Returns how long a frame lasts whose agents took `agents`, a microsecond at least.
    ///
    /// Consumes the hitch asked for, if any.
    pub(super) fn frame(&mut self, agents: Duration) -> Duration {
        // A frame takes some time, however light it is: a tick of frames
        // that took none would never end.
        (self.hitch.take())
            .unwrap_or(self.host + agents)
            .max(MIN_FRAME)
    }
}

/// Spreads `seed` over the generator's bits (`SplitMix64`), never zero.
fn scramble(seed: u64) -> u64 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (z ^ (z >> 31)).max(1)
}

/// Returns the next draw of `state` (`xorshift64`), uniform in [-1, 1].
fn uniform(state: &mut u64) -> f64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    (x >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
}
