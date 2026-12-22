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

//! The periods the machine needs: one more when it is late with every agent at
//! its floor, one fewer once the least path fits the shorter frame for a while.
//!
//! Every reading is built by hand and every duration is frame time. The headroom
//! is 10 %, so at 60 Hz the least path must fit 15 ms for one period; the hold is 5 s.

use super::super::machine_pace::{MachinePace, PaceReading};
use crate::frame_target::Cadence;
use khora_core::lane::cost::PerDevice;
use std::time::Duration;

/// The frame time between two readings.
const TICK: Duration = Duration::from_millis(100);

/// `ms` milliseconds.
fn ms(ms: f64) -> Duration {
    Duration::from_secs_f64(ms / 1_000.0)
}

/// A pace of the default headroom and hold.
fn pace() -> MachinePace {
    MachinePace::new(0.10, Duration::from_secs(5))
}

/// `host_ms` milliseconds on the host and `gpu_ms` on the graphics processor.
fn on(host_ms: f64, gpu_ms: f64) -> PerDevice<Duration> {
    PerDevice {
        cpu: ms(host_ms),
        gpu: ms(gpu_ms),
        ..PerDevice::default()
    }
}

/// What one reading says of the frames: the settled estimate of the time they
/// keep each device busy, whether the governor can still lower what an agent
/// runs, and what the last round forecast for the rows it planned and for the
/// least it would plan in the shorter frame.
#[derive(Debug, Clone, Copy)]
struct Frames {
    busy: Option<PerDevice<Duration>>,
    /// How much longer the frame is than the busiest device's time: frames held
    /// now by one device, now by another.
    in_turn: Duration,
    lever: bool,
    least: Option<PerDevice<Duration>>,
    planned: Option<PerDevice<Duration>>,
}

impl Frames {
    /// Frames of `frame_ms` of the host with every agent at its floor, forecast
    /// at `floors_ms`: the rows planned, and the least path.
    fn at_the_floor(frame_ms: f64, floors_ms: f64) -> Self {
        Self {
            busy: Some(on(frame_ms, 0.0)),
            in_turn: Duration::ZERO,
            lever: false,
            least: Some(on(floors_ms, 0.0)),
            planned: Some(on(floors_ms, 0.0)),
        }
    }

    /// Frames of `frame_ms` of the host with an agent above its floor the
    /// governor can lower: the rows planned forecast at `planned_ms`, the least
    /// path at `least_ms`.
    fn with_a_lever(frame_ms: f64, planned_ms: f64, least_ms: f64) -> Self {
        Self {
            lever: true,
            planned: Some(on(planned_ms, 0.0)),
            ..Self::at_the_floor(frame_ms, least_ms)
        }
    }

    /// The same frames before their estimate has settled.
    fn unsettled(self) -> Self {
        Self { busy: None, ..self }
    }
}

/// The period of a display of `hz`.
fn period(hz: f64) -> Duration {
    Duration::from_secs_f64(1.0 / hz)
}

/// The periods of 60 Hz `pace` asks for.
fn periods(pace: &mut MachinePace) -> u32 {
    pace.periods_of(period(60.0))
}

/// Shows `pace` one reading of `frames`, on a display of `hz` at `periods` a
/// frame; whether the periods it asks for changed.
///
/// At one period no shorter frame was planned: the reading has no least path.
fn observe_at(pace: &mut MachinePace, hz: f64, periods: u32, frames: Frames) -> bool {
    let shorter = pace.shorter_frame(period(hz));
    pace.observe(PaceReading {
        cadence: Cadence {
            period: period(hz),
            periods,
        },
        estimate: (frames.busy).map(|busy| busy.cpu.max(busy.gpu) + frames.in_turn),
        busy: frames.busy,
        lever: frames.lever,
        least: frames.least.filter(|_| shorter.is_some()),
        planned: frames.planned,
        elapsed: TICK,
    })
}

/// Shows `pace` one reading of `frames`, on a display of `hz` at the periods it
/// asks for; whether they changed.
fn observe(pace: &mut MachinePace, hz: f64, frames: Frames) -> bool {
    let periods = pace.periods_of(period(hz));
    observe_at(pace, hz, periods, frames)
}

/// Shows a new pace ten minutes at 60 Hz, `late` frames at one period and
/// `longer` ones past it; how many times it changed, and its periods at the end.
fn ten_minutes(late: Frames, longer: Frames) -> (u32, u32) {
    let mut pace = pace();
    let mut changes = 0;
    let mut restarted = false;
    for _ in 0..6_000 {
        let frames = if periods(&mut pace) == 1 {
            late
        } else {
            longer
        };
        // The governor's estimate starts again on a change.
        let frames = if restarted {
            frames.unsettled()
        } else {
            frames
        };
        restarted = observe(&mut pace, 60.0, frames);
        changes += u32::from(restarted);
    }
    (changes, periods(&mut pace))
}

/// The periods a new pace stops at on a display of `hz`, its frames always
/// late, having taken them one at a time.
fn most_periods_at(hz: f64) -> u32 {
    let mut pace = pace();
    let late = Frames::at_the_floor(250.0, 200.0);
    let changes = (0..100).filter(|_| observe(&mut pace, hz, late)).count();
    let most = pace.periods_of(period(hz));
    assert_eq!(changes, most as usize - 1, "{hz} Hz: one period at a time");
    most
}

/// Shows `pace` `count` readings of `frames` at 60 Hz; how many changed it.
fn observe_for(pace: &mut MachinePace, count: usize, frames: Frames) -> usize {
    (0..count).filter(|_| observe(pace, 60.0, frames)).count()
}

/// A pace late once at 60 Hz: two periods, its floors forecast at 16 ms in
/// frames of 20, so 4 ms spent outside the agents.
fn at_two_periods() -> MachinePace {
    let mut pace = pace();
    assert!(
        observe(&mut pace, 60.0, Frames::at_the_floor(20.0, 16.0)),
        "20 ms frames at the floor are late at 60 Hz"
    );
    assert_eq!(periods(&mut pace), 2);
    pace
}

/// **A machine late at its floor takes one more period.**
///
/// Frames of 20 ms at 60 Hz: with a lever left the pace stays at one period, with
/// none it takes a second. Late is over the setpoint, not over the headroom's
/// target: 16 ms is on time. An estimate not settled says nothing.
#[test]
fn a_machine_late_at_its_floor_takes_one_more_period() {
    let mut pace = pace();
    assert_eq!(periods(&mut pace), 1, "a pace starts at one period");

    assert_eq!(
        observe_for(&mut pace, 100, Frames::with_a_lever(20.0, 18.0, 16.0)),
        0,
        "quality can still give way"
    );
    assert_eq!(
        observe_for(&mut pace, 100, Frames::at_the_floor(16.0, 14.0)),
        0,
        "16 ms is within the 16.67 ms setpoint"
    );
    let unsettled = Frames::at_the_floor(20.0, 16.0).unsettled();
    assert_eq!(observe_for(&mut pace, 100, unsettled), 0, "not settled");
    assert_eq!(periods(&mut pace), 1);

    assert!(observe(&mut pace, 60.0, Frames::at_the_floor(20.0, 16.0)));
    assert_eq!(periods(&mut pace), 2);
}

/// **The shorter frame returns when the least path fits it, after the hold.**
///
/// At two periods, quality fills the frame: 29 ms, 25 of them planned and 4
/// outside the agents. For a minute, a least path of 16 ms, 20 with the 4, gives
/// nothing back. It then drops to 8 ms, 12 with the 4, which fit 15 ms:
/// the pace holds just under 5 s of frame time, then gives the period back.
#[test]
fn the_shorter_frame_returns_when_the_least_path_fits_it() {
    let mut pace = at_two_periods();

    let filled = observe_for(&mut pace, 600, Frames::with_a_lever(29.0, 25.0, 16.0));
    assert_eq!(filled, 0, "quality fills the frame, 16 + 4 ms do not fit");

    let fits = Frames::with_a_lever(29.0, 25.0, 8.0);
    assert_eq!(observe_for(&mut pace, 48, fits), 0, "4.8 s: still held");
    assert_eq!(observe_for(&mut pace, 5, fits), 1, "5.3 s: given back");
    assert_eq!(periods(&mut pace), 1);
}

/// **The hold starts again when the least path stops fitting.** Three seconds that
/// fit, one reading that does not, three more that fit: the period is kept.
#[test]
fn the_hold_starts_again_when_the_least_path_stops_fitting() {
    let mut pace = at_two_periods();
    let fits = Frames::with_a_lever(29.0, 25.0, 8.0);

    let mut changes = observe_for(&mut pace, 30, fits);
    changes += observe_for(&mut pace, 1, Frames::with_a_lever(29.0, 25.0, 16.0));
    changes += observe_for(&mut pace, 30, fits);
    assert_eq!(changes, 0, "no 5 s without a break");

    assert_eq!(observe_for(&mut pace, 23, fits), 1, "then 5.3 s of them");
    assert_eq!(periods(&mut pace), 1);
}

/// **With no least path known, the pace holds.** A minute of frames that say
/// nothing of it gives no period back.
#[test]
fn a_pace_holds_while_no_least_path_is_known() {
    let mut pace = at_two_periods();
    let unknown = Frames {
        least: None,
        planned: None,
        ..Frames::with_a_lever(5.0, 0.0, 0.0)
    };

    assert_eq!(observe_for(&mut pace, 600, unknown), 0);
    assert_eq!(periods(&mut pace), 2);
}

/// **What a frame spends outside the agents is kept while nothing is settled.**
///
/// Four milliseconds were read outside the agents, then a minute passes with no
/// settled estimate: a least path of 12 ms, which alone fits 15, is 16 with the 4
/// and gives nothing back.
#[test]
fn what_a_frame_spends_outside_the_agents_is_kept_while_nothing_is_settled() {
    let mut pace = at_two_periods();
    let unsettled = Frames::with_a_lever(29.0, 25.0, 12.0).unsettled();

    assert_eq!(observe_for(&mut pace, 600, unsettled), 0);
    assert_eq!(periods(&mut pace), 2);
}

/// **A frame shorter than planned takes nothing off the least path.** Frames of
/// 20 ms planned at 25 leave a least path of 16 ms at 16: it does not fit 15.
#[test]
fn a_frame_shorter_than_planned_takes_nothing_off_the_least_path() {
    let mut pace = at_two_periods();

    let shorter = Frames::with_a_lever(20.0, 25.0, 16.0);

    assert_eq!(observe_for(&mut pace, 600, shorter), 0);
    assert_eq!(periods(&mut pace), 2);
}

/// **A load does not hold the pace down for ever.**
///
/// Floors of 5 ms and 40 outside the agents, a heavy load, take the machine to
/// three periods of 60 Hz. The load passed, 4 ms are left outside and quality
/// fills whatever frame there is: the least path would fit one period, and both
/// come back, one hold each, for good.
#[test]
fn a_load_does_not_hold_the_pace_down_for_ever() {
    let mut pace = pace();
    let mut restarted = false;
    // The governor's estimate starts again on a change.
    let mut show = |pace: &mut MachinePace, frames: Frames| {
        let frames = if restarted {
            frames.unsettled()
        } else {
            frames
        };
        restarted = observe(pace, 60.0, frames);
        restarted
    };

    for _ in 0..100 {
        show(&mut pace, Frames::at_the_floor(45.0, 5.0));
    }
    assert_eq!(periods(&mut pace), 3, "45 ms frames at the floor");

    let mut changes = Vec::new();
    for tick in 1..=600 {
        let filled = f64::from(periods(&mut pace)) * 15.0;
        if show(&mut pace, Frames::with_a_lever(filled, filled - 4.0, 5.0)) {
            changes.push((tick, periods(&mut pace)));
        }
    }

    let returned: Vec<u32> = changes.iter().map(|(_, periods)| *periods).collect();
    assert_eq!(returned, [2, 1], "every period comes back: {changes:?}");
    assert!(
        changes.last().is_some_and(|(tick, _)| *tick <= 110),
        "two holds of 5 s, at 100 ms a reading: {changes:?}"
    );
}

/// **A machine late under a cap takes one period more than the cap.**
///
/// Heat asks 5 periods of a 144 Hz display, 34.7 ms, and the pace one. Frames of
/// 30 ms are on time; frames of 40 ms at the floor take a sixth period, not a
/// second one the cap would hide.
#[test]
fn a_machine_late_under_a_cap_takes_one_more_than_the_cap() {
    let mut pace = pace();

    assert!(!observe_at(
        &mut pace,
        144.0,
        5,
        Frames::at_the_floor(30.0, 28.0)
    ));
    assert_eq!(pace.periods_of(period(144.0)), 1, "on time under the cap");

    assert!(observe_at(
        &mut pace,
        144.0,
        5,
        Frames::at_the_floor(40.0, 38.0)
    ));
    assert_eq!(pace.periods_of(period(144.0)), 6);
}

/// **A machine between two paces does not flap.**
///
/// The floors are forecast at 14 ms, which alone fit 15, and frames cost 1.3
/// times that: 18.2 ms, late at 60 Hz. Over ten minutes the pace changes once,
/// whether quality fills the longer frame, the same 4.2 ms outside the agents,
/// or no agent has an upgrade to take.
#[test]
fn a_machine_between_two_paces_does_not_flap() {
    let late = Frames::at_the_floor(18.2, 14.0);
    for longer in [Frames::with_a_lever(29.0, 24.8, 14.0), late] {
        assert_eq!(ten_minutes(late, longer), (1, 2), "at length: {longer:?}");
    }
}

/// **A graphics processor hidden by a host upgrade still holds the pace.**
///
/// The GPU takes 20 ms a frame outside the agents, over a period of 60 Hz; the
/// one agent takes 2 ms of the host, 20 with its upgrade. In the longer frame
/// the upgrade runs beside the GPU's work and is as long: the pace changes once
/// in ten minutes. The GPU's work gone, the same upgrade hides nothing, and the
/// period comes back.
#[test]
fn a_gpu_hidden_by_a_host_upgrade_still_holds_the_pace() {
    let late = Frames {
        busy: Some(on(2.0, 20.0)),
        ..Frames::at_the_floor(2.0, 2.0)
    };
    let upgraded = Frames {
        busy: Some(on(20.0, 20.0)),
        ..Frames::with_a_lever(20.0, 20.0, 2.0)
    };
    assert_eq!(ten_minutes(late, upgraded), (1, 2));

    let mut pace = pace();
    assert!(observe(&mut pace, 60.0, late), "20 ms on the GPU is late");
    assert_eq!(observe_for(&mut pace, 100, upgraded), 0);
    let freed = Frames::with_a_lever(20.0, 20.0, 2.0);
    assert_eq!(observe_for(&mut pace, 60, freed), 1, "the GPU is free");
}

/// **Frames held in turn by two devices do not cycle the pace.**
///
/// The host takes 18 ms of one frame and 6 of the next, the GPU the reverse:
/// every frame lasts 18 ms, late at 60 Hz, though either device is busy 12 on
/// average. A least path of 1 ms and the 11 beyond it would fit 15 ms, but the
/// frames are 6 longer than that: over ten minutes the pace changes once, and a
/// silence gives nothing back. Only 2 ms longer, 14 in all, the period returns.
#[test]
fn frames_held_in_turn_by_two_devices_do_not_cycle_the_pace() {
    let late = Frames {
        busy: Some(on(12.0, 12.0)),
        in_turn: ms(6.0),
        ..Frames::at_the_floor(12.0, 1.0)
    };
    assert_eq!(ten_minutes(late, late), (1, 2));

    let mut pace = pace();
    assert!(observe(&mut pace, 60.0, late), "18 ms frames are late");
    assert_eq!(observe_for(&mut pace, 100, late.unsettled()), 0, "silence");
    let closer = Frames {
        in_turn: ms(2.0),
        ..late
    };
    assert_eq!(observe_for(&mut pace, 60, closer), 1, "14 ms fit");
}

/// **The shorter frame is one period less than the pace's.** At 60 Hz, none at
/// one period, 16.67 ms at two and 33.33 at three.
#[test]
fn the_shorter_frame_is_one_period_less() {
    let mut pace = pace();
    let late = Frames::at_the_floor(250.0, 200.0);
    let is = |shorter: Option<Duration>, expected: f64| {
        shorter.is_some_and(|shorter| shorter.abs_diff(ms(expected)) < Duration::from_micros(1))
    };

    assert_eq!(pace.shorter_frame(period(60.0)), None, "at one period");
    observe(&mut pace, 60.0, late);
    assert!(is(pace.shorter_frame(period(60.0)), 1_000.0 / 60.0));
    observe(&mut pace, 60.0, late);
    assert!(is(pace.shorter_frame(period(60.0)), 2_000.0 / 60.0));
}

/// **A row that has gone does not hold the pace.**
///
/// The pace took a second period with a row of 3 ms the governor could not lower,
/// over floors of 4 ms and 10 ms outside the agents. The row then goes: the
/// least path is the floors', and frames of 14 ms fit the 15 of one period. The
/// period comes back after the hold.
#[test]
fn a_row_since_gone_does_not_hold_the_pace() {
    let mut pace = pace();
    let late = Frames {
        lever: false,
        ..Frames::with_a_lever(17.0, 7.0, 4.0)
    };
    assert!(observe(&mut pace, 60.0, late), "17 ms, nothing to lower");

    let gone = Frames::at_the_floor(14.0, 4.0);
    assert_eq!(observe_for(&mut pace, 48, gone), 0, "4.8 s: still held");
    assert_eq!(observe_for(&mut pace, 5, gone), 1, "5.3 s: given back");
    assert_eq!(periods(&mut pace), 1);
}

/// **A pace never aims past 50 ms.**
///
/// A machine always late stops at 3 periods of 60 Hz and 12 of 240 Hz, both 50
/// ms, and at 7 of 144 Hz, 48.6 ms. A display slower than 20 Hz stays at one.
#[test]
fn a_pace_never_aims_past_fifty_milliseconds() {
    for (hz, most) in [(60.0, 3), (144.0, 7), (240.0, 12), (10.0, 1)] {
        assert_eq!(most_periods_at(hz), most, "{hz} Hz");
    }
}

/// **A 60 Hz display that reports a little less stops at three periods too.**
///
/// Three periods of 59 Hz are 50.8 ms and of 59.94 Hz 50.1 ms. Of 58 Hz they
/// are 51.7 ms, more than a rounding: two.
#[test]
fn a_display_a_hair_under_sixty_hertz_stops_at_three_periods() {
    for (hz, most) in [(59.94, 3), (59.0, 3), (58.0, 2)] {
        assert_eq!(most_periods_at(hz), most, "{hz} Hz");
    }
}

/// **Periods counted on a faster display are held to 50 ms on a slower one.**
///
/// Seven periods of 144 Hz are 48.6 ms; at 60 Hz they would be 116.7 ms. Asked
/// for periods of 60 Hz, the pace answers three before any frame ran there; and
/// a first reading there, its estimate not settled, brings it to three.
#[test]
fn periods_of_a_faster_display_are_held_to_fifty_milliseconds() {
    let late = Frames::at_the_floor(250.0, 200.0);
    let at_seven = || {
        let mut pace = pace();
        for _ in 0..100 {
            observe(&mut pace, 144.0, late);
        }
        assert_eq!(pace.periods_of(period(144.0)), 7);
        pace
    };

    assert_eq!(periods(&mut at_seven()), 3, "before any reading");

    let mut pace = at_seven();
    let moved = observe_at(&mut pace, 60.0, 7, late.unsettled());
    assert!(moved, "the periods changed");
    assert_eq!(periods(&mut pace), 3);
}
