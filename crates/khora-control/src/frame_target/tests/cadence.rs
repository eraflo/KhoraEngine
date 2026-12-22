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

//! The cadence: the display's period, and how many of them heat, battery, the
//! application and the machine ask a frame to last.

use crate::dcc_context::{BatteryLevel, HardwareState, ThermalStatus};
use crate::frame_target::{Cadence, FrameTarget};
use std::time::Duration;

/// A cool machine on mains power, its window on a display of `hz`.
fn on_display(hz: f32) -> HardwareState {
    HardwareState {
        display_hz: Some(hz),
        ..HardwareState::default()
    }
}

/// The periods `target` asks of a display of `hz`, nothing else slowing it.
fn periods(hz: f32, target: FrameTarget) -> u32 {
    Cadence::of(&on_display(hz), target, 1).periods
}

/// Asserts `setpoint` is `ms` milliseconds, to a microsecond.
fn assert_ms(setpoint: Duration, ms: f64, what: &str) {
    let read = setpoint.as_secs_f64() * 1_000.0;
    assert!((read - ms).abs() < 1e-3, "{what}: {read} ms, not {ms}");
}

/// **The setpoint is one period of the display.** 60, 144 and 240 Hz aim for
/// 16.67, 6.94 and 4.17 ms.
#[test]
fn the_setpoint_is_one_period_of_the_display() {
    for hz in [60.0_f32, 144.0, 240.0] {
        let cadence = Cadence::of(&on_display(hz), FrameTarget::Display, 1);

        let period_ms = 1_000.0 / f64::from(hz);
        assert_eq!(cadence.periods, 1, "{hz} Hz");
        assert_ms(cadence.period, period_ms, "the period");
        assert_ms(cadence.setpoint(), period_ms, "the setpoint");
    }
}

/// **The setpoint is the period times the periods.** Three periods of 144 Hz
/// are 20.83 ms.
#[test]
fn the_setpoint_is_the_period_times_the_periods() {
    let cadence = Cadence {
        period: Duration::from_nanos(6_944_444),
        periods: 3,
    };

    assert_eq!(cadence.setpoint(), Duration::from_nanos(20_833_332));
}

/// **An unknown display is taken as 60 Hz.** No rate, or one no display has
/// (0, a negative one, not a number, infinite), aims for 16.67 ms.
#[test]
fn an_unknown_display_is_taken_as_sixty_hertz() {
    for hz in [
        None,
        Some(0.0),
        Some(-60.0),
        Some(f32::NAN),
        Some(f32::INFINITY),
    ] {
        let hardware = HardwareState {
            display_hz: hz,
            ..HardwareState::default()
        };

        let cadence = Cadence::of(&hardware, FrameTarget::Display, 1);

        assert_eq!(cadence.periods, 1, "{hz:?}");
        assert_ms(cadence.setpoint(), 1_000.0 / 60.0, &format!("{hz:?}"));
    }
}

/// **A rate whose period is no duration is taken as 60 Hz.** Two rates so low
/// that a period overflows a [`Duration`], and one so high that a period rounds
/// to nothing: none is a display's.
#[test]
fn a_rate_whose_period_is_no_duration_is_taken_as_sixty_hertz() {
    for hz in [f32::MIN_POSITIVE, 1e-20, 1e12] {
        let setpoint = std::panic::catch_unwind(|| {
            Cadence::of(&on_display(hz), FrameTarget::Display, 1).setpoint()
        });

        let setpoint = setpoint.unwrap_or_else(|_| panic!("a display of {hz:e} Hz panicked"));
        assert_ms(setpoint, 1_000.0 / 60.0, &format!("{hz:e} Hz"));
    }
}

/// **A display runs between 1 and 100 000 Hz.** Both limits are a display's
/// rate; a hair past either is a wrong reading, taken as 60 Hz.
#[test]
fn a_display_runs_between_one_and_a_hundred_thousand_hertz() {
    for (hz, read_as) in [
        (1.0, 1.0),
        (0.99, 60.0),
        (100_000.0, 100_000.0),
        (100_100.0, 60.0),
    ] {
        let period = Cadence::of(&on_display(hz), FrameTarget::Display, 1).period;

        assert_ms(period, 1_000.0 / read_as, &format!("{hz} Hz"));
    }
}

/// **Heat and battery cap the rate, in whole periods.**
///
/// Relaxed (throttling heat, a low battery) is at most 30 frames a second,
/// critical at most 20: 2 and 3 periods at 60 Hz, 5 and 8 at 144 Hz, 8 and 12
/// at 240 Hz. A warm machine and a high battery cap nothing.
#[test]
fn heat_and_battery_cap_the_rate_in_whole_periods() {
    for (hz, relaxed, critical) in [(60.0, 2, 3), (144.0, 5, 8), (240.0, 8, 12)] {
        for (thermal, battery, expected) in [
            (ThermalStatus::Warm, BatteryLevel::High, 1),
            (ThermalStatus::Throttling, BatteryLevel::Mains, relaxed),
            (ThermalStatus::Critical, BatteryLevel::Mains, critical),
            (ThermalStatus::Cool, BatteryLevel::Low, relaxed),
            (ThermalStatus::Cool, BatteryLevel::Critical, critical),
        ] {
            let hardware = HardwareState {
                thermal,
                battery,
                ..on_display(hz)
            };

            let cadence = Cadence::of(&hardware, FrameTarget::Display, 1);

            assert_eq!(
                cadence.periods, expected,
                "{hz} Hz, {thermal:?}, {battery:?}"
            );
        }
    }
}

/// **The slowest of heat, battery, application and machine wins.**
///
/// On a 144 Hz display, throttling heat asks 5 periods and a critical battery
/// 8. An application at 60 asks 3 and changes nothing; one at 10 asks 15; a
/// machine needing 9 or 20 periods gets them.
#[test]
fn the_slowest_of_heat_battery_application_and_machine_wins() {
    let hot = HardwareState {
        thermal: ThermalStatus::Throttling,
        ..on_display(144.0)
    };
    let hot_and_empty = HardwareState {
        battery: BatteryLevel::Critical,
        ..hot.clone()
    };
    let periods =
        |hardware: &HardwareState, target, machine| Cadence::of(hardware, target, machine).periods;

    assert_eq!(periods(&hot, FrameTarget::Rate(60.0), 2), 5, "the heat");
    assert_eq!(
        periods(&hot_and_empty, FrameTarget::Rate(60.0), 2),
        8,
        "the battery"
    );
    assert_eq!(
        periods(&hot_and_empty, FrameTarget::Rate(10.0), 9),
        15,
        "the application"
    );
    assert_eq!(
        periods(&hot_and_empty, FrameTarget::Rate(10.0), 20),
        20,
        "the machine"
    );
}

/// **A rate is a ceiling, in whole periods.** 30 on a 144 Hz display is 5
/// periods (28.8 frames a second, never 36); a rate above the display's is one.
#[test]
fn a_rate_is_a_ceiling_in_whole_periods() {
    assert_eq!(periods(144.0, FrameTarget::Rate(30.0)), 5);
    assert_eq!(periods(60.0, FrameTarget::Rate(30.0)), 2);
    assert_eq!(periods(60.0, FrameTarget::Rate(240.0)), 1);
    assert_eq!(periods(60.0, FrameTarget::Rate(60.0)), 1);
}

/// **A rate a hair off the display's is one period.** 59.94 against 60 Hz, both
/// ways, and against twice the display's rate two periods, not three.
#[test]
fn a_rate_a_hair_off_the_display_is_one_period() {
    assert_eq!(periods(60.0, FrameTarget::Rate(59.94)), 1);
    assert_eq!(periods(59.94, FrameTarget::Rate(60.0)), 1);
    assert_eq!(periods(120.0, FrameTarget::Rate(59.94)), 2);
    assert_eq!(periods(119.88, FrameTarget::Rate(60.0)), 2);
}

/// **A rate that is no frame rate reads as the display's.** Not a number,
/// infinite, 0 or negative: one period.
#[test]
fn a_rate_that_is_no_frame_rate_reads_as_the_displays() {
    for rate in [f32::NAN, f32::INFINITY, 0.0, -30.0] {
        assert_eq!(periods(144.0, FrameTarget::Rate(rate)), 1, "{rate}");
    }
}
