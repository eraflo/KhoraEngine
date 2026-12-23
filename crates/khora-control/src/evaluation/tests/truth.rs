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

//! What the simulated work truly takes: draws within the noise, from the seed, and
//! frames of a host part, their agents, and the odd hitch.

use super::*;

use crate::evaluation::truth::Truth;

/// How many draws a test looks at.
const DRAWS: usize = 1_000;

/// The mean every draw is asked for, in seconds: 10 ms.
const MEAN: f64 = 0.010;

/// The draws of a truth of no host part, varying by `noise`, from `seed`.
fn draws(noise: f64, seed: u64) -> Vec<Duration> {
    let mut truth = Truth::new(Duration::ZERO, seed);
    truth.set_noise(noise);
    (0..DRAWS).map(|_| truth.draw(MEAN)).collect()
}

/// **One seed draws the same twice**, and another seed draws otherwise. Seed zero draws
/// noise as any other.
#[test]
fn one_seed_draws_the_same_twice() {
    assert_eq!(draws(0.2, 11), draws(0.2, 11));
    assert_ne!(draws(0.2, 11), draws(0.2, 12));

    let from_zero = draws(0.2, 0);
    assert!(from_zero.iter().any(|&drawn| drawn != from_zero[0]));
}

/// **A draw stays within the noise of its mean, on both sides of it.** Varying by a
/// fifth, a thousand draws of 10 ms all fall between 8 and 12 ms, and come near both.
#[test]
fn a_draw_stays_within_the_noise_of_its_mean() {
    let drawn = draws(0.2, 3);

    let least = drawn.iter().min().copied().unwrap_or_default();
    let most = drawn.iter().max().copied().unwrap_or_default();
    assert!(least >= ms(8.0) && most <= ms(12.0), "{least:?}..{most:?}");
    assert!(least < ms(8.2) && most > ms(11.8), "{least:?}..{most:?}");
}

/// **A noise larger than the mean draws no time below zero.** Varying by three times
/// the mean, some draws would be negative: they take no time.
#[test]
fn a_noise_larger_than_the_mean_draws_no_time_below_zero() {
    let drawn = draws(3.0, 3);

    assert!(drawn.contains(&Duration::ZERO));
    assert!(drawn.iter().any(|&drawn| drawn > ms(20.0)));
}

/// **Without noise a draw is its mean**: before any noise is set, and with a negative
/// one, which is none.
#[test]
fn without_noise_a_draw_is_its_mean() {
    let mut truth = Truth::new(ms(4.0), 3);
    assert_eq!(truth.draw(MEAN), ms(10.0));

    truth.set_noise(-0.5);
    assert_eq!(truth.draw(MEAN), ms(10.0));
    assert_eq!(truth.draw(0.0), Duration::ZERO);
}

/// **Each draw advances the generator, noise or not.** A truth given its noise after ten
/// draws goes on as one that had it from the start.
#[test]
fn a_draw_advances_the_generator_even_without_noise() {
    let mut late = Truth::new(Duration::ZERO, 5);
    for _ in 0..10 {
        late.draw(MEAN);
    }
    late.set_noise(0.2);

    let then: Vec<Duration> = (10..DRAWS).map(|_| late.draw(MEAN)).collect();

    assert_eq!(then, draws(0.2, 5)[10..]);
}

/// **A frame lasts its host part and its agents**, the host part set last.
#[test]
fn a_frame_lasts_its_host_part_and_its_agents() {
    let mut truth = Truth::new(ms(4.0), 0);
    assert_eq!(truth.frame(ms(3.0)), ms(7.0));

    truth.set_host(ms(1.0));
    assert_eq!(truth.frame(ms(3.0)), ms(4.0));
}

/// **A hitch lasts one frame**, in place of the frame's work, longer or shorter; of two
/// asked for before a frame, the last is the one.
#[test]
fn a_hitch_lasts_one_frame() {
    let mut truth = Truth::new(ms(4.0), 0);
    for hitch in [ms(50.0), ms(1.0)] {
        truth.hitch(ms(200.0));
        truth.hitch(hitch);

        assert_eq!(truth.frame(ms(3.0)), hitch, "alone, whatever the work");
        assert_eq!(truth.frame(ms(3.0)), ms(7.0), "and once");
    }
}

/// **A frame takes at least a microsecond**, with no work at all or a hitch of nothing.
#[test]
fn a_frame_takes_at_least_a_microsecond() {
    let mut truth = Truth::new(Duration::ZERO, 0);
    let shortest = Duration::from_micros(1);

    assert_eq!(truth.frame(Duration::ZERO), shortest);
    truth.hitch(Duration::ZERO);
    assert_eq!(truth.frame(ms(3.0)), shortest);
}
