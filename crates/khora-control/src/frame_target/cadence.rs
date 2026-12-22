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

//! The cadence frames are shown at: the display's period, and how many of them
//! a frame lasts.

use super::FrameTarget;
use crate::dcc_context::HardwareState;
use khora_core::platform::{BatteryLevel, ThermalStatus};
use std::ops::RangeInclusive;
use std::time::Duration;

/// The refresh rate a display whose rate is unknown is taken at (Hz).
const UNKNOWN_DISPLAY_HZ: f64 = 60.0;
/// The rates a display can have (Hz): any other is a wrong reading.
const DISPLAY_RATES: RangeInclusive<f64> = 1.0..=100_000.0;
/// The most frames a second under throttling heat or on a low battery.
const RELAXED_RATE: f64 = 30.0;
/// The most frames a second under critical heat or on a critical battery.
const CRITICAL_RATE: f64 = 20.0;
/// How far under a whole count of periods a rate may fall and still get it: a
/// 60 Hz display often reports 59.94.
const RATE_TOLERANCE: f64 = 0.01;

/// How long a frame lasts, in whole periods of the display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cadence {
    /// The display's period: the time between two refreshes.
    pub period: Duration,
    /// The periods one frame lasts, at least 1.
    pub periods: u32,
}

impl Cadence {
    /// Returns the cadence for `hardware`'s display, heat and battery, the
    /// application's `target` and the periods the `machine` needs, at least 1.
    ///
    /// The slowest of them wins. A display whose rate is unknown is taken as 60 Hz.
    pub fn of(hardware: &HardwareState, target: FrameTarget, machine: u32) -> Self {
        let (hz, period) = display(hardware);
        let application = match target {
            FrameTarget::Rate(rate) if is_rate(rate) => periods_at_most(hz, f64::from(rate)),
            FrameTarget::Rate(_) | FrameTarget::Display => 1,
        };
        let heat = match hardware.thermal {
            ThermalStatus::Critical => periods_at_most(hz, CRITICAL_RATE),
            ThermalStatus::Throttling => periods_at_most(hz, RELAXED_RATE),
            ThermalStatus::Warm | ThermalStatus::Cool => 1,
        };
        let battery = match hardware.battery {
            BatteryLevel::Critical => periods_at_most(hz, CRITICAL_RATE),
            BatteryLevel::Low => periods_at_most(hz, RELAXED_RATE),
            BatteryLevel::High | BatteryLevel::Mains => 1,
        };
        Self {
            period,
            periods: application.max(heat).max(battery).max(machine).max(1),
        }
    }

    /// Returns the frame time aimed for: the period times the periods.
    pub fn setpoint(&self) -> Duration {
        self.period.saturating_mul(self.periods)
    }
}

/// Returns `hardware`'s display's rate, in Hz, and its period.
///
/// 60 Hz when the rate is unknown, or is none a display has.
pub(crate) fn display(hardware: &HardwareState) -> (f64, Duration) {
    let hz = (hardware.display_hz)
        .map(f64::from)
        .filter(|hz| DISPLAY_RATES.contains(hz))
        .unwrap_or(UNKNOWN_DISPLAY_HZ);
    (hz, Duration::from_secs_f64(1.0 / hz))
}

/// Returns whether `rate` is a number of frames a second.
fn is_rate(rate: f32) -> bool {
    rate.is_normal() && rate > 0.0
}

/// Returns the fewest periods of a display of `hz` that make at most `rate`
/// frames a second, at least 1.
fn periods_at_most(hz: f64, rate: f64) -> u32 {
    // A float past `u32` saturates.
    ((hz / rate - RATE_TOLERANCE).ceil() as u32).max(1)
}
