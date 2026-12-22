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

//! The periods of the display the machine needs for one frame.

use super::Cadence;
use khora_core::lane::cost::{Device, PerDevice};
use std::time::Duration;

/// The longest frame a machine is slowed to: past it, a slower frame helps no
/// one, and the agents at their floors are all there is to give.
const LONGEST_FRAME: Duration = Duration::from_millis(50);
/// What the longest frame forgives: a 60 Hz display often reports 59, and three
/// of its periods last 50.8 ms.
const ROUNDING: Duration = Duration::from_millis(1);

/// What the pace reads on one DCC tick.
pub(crate) struct PaceReading {
    /// The cadence in force.
    pub(crate) cadence: Cadence,
    /// The governor's estimate of the frame; `None` until it has settled.
    pub(crate) estimate: Option<Duration>,
    /// The governor's estimate of each device's busy time; `None` until it has settled.
    pub(crate) busy: Option<PerDevice<Duration>>,
    /// Whether the governor can still lower what some agent runs.
    pub(crate) lever: bool,
    /// The critical path on each device of the rows the last round would plan in
    /// a frame one period shorter, at the governor's lowest multiplier.
    ///
    /// `None` when it was not asked, as at one period.
    pub(crate) least: Option<PerDevice<Duration>>,
    /// The last round's critical path on each device, with the rows it planned.
    pub(crate) planned: Option<PerDevice<Duration>>,
    /// The frame time since the last reading.
    pub(crate) elapsed: Duration,
}

/// How many periods of the display the machine needs for one frame.
///
/// One more when a frame is late and the governor has nothing left to lower. One
/// fewer when the least the governor could lend would fit the shorter frame: quality fills whatever frame it is
/// given, so the frames themselves never show that a shorter one would do.
///
/// See the book: concepts/arbiter.md, "The machine's pace".
pub(crate) struct MachinePace {
    headroom: f32,
    hold: Duration,
    periods: u32,
    /// What a frame takes beyond the agents' planned path, as last measured.
    ///
    /// Held per device: they work at the same time, so one device's agents
    /// would hide what another does beyond them.
    beyond: PerDevice<Duration>,
    /// What the frame's estimate takes over the busiest device's, as last
    /// measured: frames held now by one device, now by another.
    in_turn: Duration,
    /// How long the least path has fitted the shorter frame without a break.
    fitted: Duration,
}

impl MachinePace {
    /// Creates a pace of one period.
    ///
    /// A period is given back once the least path has fitted the shorter frame,
    /// less its `headroom`, for `hold` of frame time.
    pub(crate) fn new(headroom: f32, hold: Duration) -> Self {
        Self {
            headroom,
            hold,
            periods: 1,
            beyond: PerDevice::default(),
            in_turn: Duration::ZERO,
            fitted: Duration::ZERO,
        }
    }

    /// Returns the periods of `period` one frame needs, at least 1.
    ///
    /// Periods counted on a faster display are longer on a slower one: they are
    /// first cut to the longest frame a machine is slowed to.
    pub(crate) fn periods_of(&mut self, period: Duration) -> u32 {
        self.periods = self.periods.min(most_periods(period));
        self.periods
    }

    /// Observes one reading; returns whether the periods changed.
    pub(crate) fn observe(&mut self, seen: PaceReading) -> bool {
        let before = self.periods;
        let period = seen.cadence.period;
        if let (Some(estimate), Some(busy), Some(planned)) =
            (seen.estimate, seen.busy, seen.planned)
        {
            let busiest = (Device::ALL.into_iter())
                .map(|device| device.get(&busy))
                .max()
                .unwrap_or_default();
            self.beyond = less(&busy, &planned);
            self.in_turn = estimate.saturating_sub(busiest);
        }

        let late = seen.estimate.is_some_and(|e| e > seen.cadence.setpoint());
        if late && !seen.lever {
            // Under a cap, the frame that is late is the cap's.
            self.periods = self.periods.max(seen.cadence.periods).saturating_add(1);
            self.fitted = Duration::ZERO;
        } else if self.fits_one_fewer(period, seen.least.as_ref()) {
            self.fitted = self.fitted.saturating_add(seen.elapsed);
            if self.fitted >= self.hold {
                self.periods -= 1;
                self.fitted = Duration::ZERO;
            }
        } else {
            self.fitted = Duration::ZERO;
        }
        self.periods_of(period) != before
    }

    /// Returns the frame one period of `period` shorter; `None` at one period.
    pub(crate) fn shorter_frame(&self, period: Duration) -> Option<Duration> {
        (self.periods > 1).then(|| period.saturating_mul(self.periods - 1))
    }

    /// Returns whether the `least` path, with what a frame takes beyond the
    /// agents, fits a frame one period shorter on every device.
    fn fits_one_fewer(&self, period: Duration, least: Option<&PerDevice<Duration>>) -> bool {
        let (Some(shorter), Some(least)) = (self.shorter_frame(period), least) else {
            return false;
        };
        let room = shorter.as_secs_f64() * f64::from(1.0 - self.headroom);
        Device::ALL.into_iter().all(|device| {
            let path = (device.get(least))
                .saturating_add(device.get(&self.beyond))
                .saturating_add(self.in_turn);
            path.as_secs_f64() <= room
        })
    }
}

/// Returns `time` less `taken` on each device, never below zero.
fn less(time: &PerDevice<Duration>, taken: &PerDevice<Duration>) -> PerDevice<Duration> {
    let mut left = PerDevice::default();
    for device in Device::ALL {
        *device.get_mut(&mut left) = device.get(time).saturating_sub(device.get(taken));
    }
    left
}

/// Returns the most `period`s that fit [`LONGEST_FRAME`], at least 1.
fn most_periods(period: Duration) -> u32 {
    let most = (LONGEST_FRAME + ROUNDING).as_nanos() / period.as_nanos().max(1);
    u32::try_from(most).unwrap_or(u32::MAX).max(1)
}
