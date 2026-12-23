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

//! What a run's record measures: overruns, quality, prediction error, row changes and
//! decision times.

use super::*;

use crate::evaluation::sim_log::SimLog;

/// A frame started at `at` that lasted `time`.
fn frame(at: Duration, time: Duration) -> SimFrame {
    SimFrame { at, time }
}

/// A decision of the governor made at `at`.
fn decision(at: Duration) -> SimDecision {
    SimDecision {
        at,
        multiplier: 1.0,
        lever: true,
    }
}

/// A log holding `frames`, and nothing else.
fn log_of(frames: impl IntoIterator<Item = SimFrame>) -> SimLog {
    let mut log = SimLog::default();
    log.frames.extend(frames);
    log
}

/// A frame's length just over the setpoint.
fn over() -> Duration {
    setpoint() + Duration::from_nanos(1)
}

/// **An empty log measures zero everywhere**, whether or not time has elapsed.
#[test]
fn an_empty_log_measures_zero_everywhere() {
    for clock in [Duration::ZERO, Duration::from_secs(60)] {
        assert_eq!(
            SimLog::default().metrics(clock),
            SimMetrics {
                frames: 0,
                frames_over: 0,
                frames_over_steady: 0,
                worst_frame: Duration::ZERO,
                quality_mean: 0.0,
                row_changes_per_minute: 0.0,
                prediction_error: 0.0,
                decision_time_mean: Duration::ZERO,
                decision_time_max: Duration::ZERO,
                refusals: 0,
                decisions: 0,
            },
            "after {clock:?}"
        );
    }
}

/// **A frame is over past the setpoint, not at it.** Of a short frame, one of exactly
/// the setpoint, one a nanosecond longer and one of 40 ms, the last two are over; the
/// longest is the worst.
#[test]
fn a_frame_is_over_past_the_setpoint_not_at_it() {
    let log = log_of([
        frame(ms(0.0), ms(3.0)),
        frame(ms(3.0), ms(40.0)),
        frame(ms(43.0), setpoint()),
        frame(ms(60.0), over()),
    ]);

    let metrics = log.metrics(ms(77.0));

    assert_eq!(metrics.frames, 4);
    assert_eq!(metrics.frames_over, 2);
    assert_eq!(metrics.worst_frame, ms(40.0));
}

/// **The steady overruns start at the first decision and skip half a second after a
/// load's step.** Every frame is over the setpoint, the governor decides at 1 s and 4 s,
/// and a load steps at 2 s: a frame started before 1 s, or from 2 s up to 2.5 s, is not
/// steady; those at either end outside are.
#[test]
fn the_steady_overruns_start_at_the_first_decision_and_skip_each_load_step() {
    let counted = |at_ms: f64| {
        let mut log = log_of([frame(ms(at_ms), over())]);
        log.decisions
            .extend([decision(ms(1_000.0)), decision(ms(4_000.0))]);
        log.load_steps.push(ms(2_000.0));
        let metrics = log.metrics(ms(5_000.0));
        assert_eq!(metrics.frames_over, 1, "over all the same, at {at_ms} ms");
        metrics.frames_over_steady
    };

    for at_ms in [0.0, 999.0, 2_000.0, 2_499.0] {
        assert_eq!(counted(at_ms), 0, "started at {at_ms} ms");
    }
    for at_ms in [1_000.0, 1_999.0, 2_500.0, 4_500.0] {
        assert_eq!(counted(at_ms), 1, "started at {at_ms} ms");
    }
}

/// **No frame is steady before a decision, nor under the setpoint after one.** With no
/// decision at all an overrun is not steady; after one, a frame within the setpoint is
/// not counted.
#[test]
fn no_frame_is_a_steady_overrun_without_a_decision_or_within_the_setpoint() {
    let mut log = log_of([frame(ms(500.0), over()), frame(ms(520.0), setpoint())]);
    assert_eq!(log.metrics(ms(540.0)).frames_over_steady, 0);

    log.decisions.push(decision(ms(0.0)));
    assert_eq!(log.metrics(ms(540.0)).frames_over_steady, 1);
}

/// **The quality is each row's, weighed, summed over a frame and averaged over the
/// frames.** Two frames of two rows, each row weighing three quarters: 1.0 and 0.5, then
/// 0.25 and 0.25, make a mean of 0.75.
#[test]
fn the_quality_is_weighed_summed_over_the_rows_and_averaged_over_the_frames() {
    let mut log = log_of([frame(ms(0.0), ms(2.0)), frame(ms(2.0), ms(2.0))]);
    for quality in [1.0, 0.5, 0.25, 0.25] {
        log.row_ran(quality, 0.001, ms(1.0));
    }

    let mean = log.metrics(ms(4.0)).quality_mean;

    assert!((mean - 0.75).abs() < 1e-12, "{mean}");
}

/// **The prediction error is relative to the truth, a zero truth left out.** 2 ms
/// predicted for 1 ms is wrong by 1, 3 ms for 4 ms by a quarter: 0.625 on average. A row
/// that took nothing adds no error, though its quality counts.
#[test]
fn the_prediction_error_is_relative_to_the_truth_and_leaves_a_zero_truth_out() {
    let mut log = log_of([frame(ms(0.0), ms(5.0))]);
    log.row_ran(1.0, 0.002, Duration::ZERO);
    let untimed = log.metrics(ms(5.0));
    assert_eq!(untimed.prediction_error, 0.0, "nothing to compare with");
    assert!(untimed.quality_mean > 0.0, "{untimed:?}");

    log.row_ran(1.0, 0.002, ms(1.0));
    log.row_ran(1.0, 0.003, ms(4.0));

    let error = log.metrics(ms(5.0)).prediction_error;
    assert!((error - 0.625).abs() < 1e-9, "{error}");
}

/// **The row changes are counted per minute of frame time.** Three changes in half a
/// minute are six a minute; with no time elapsed, none.
#[test]
fn the_row_changes_are_counted_per_minute_of_frame_time() {
    let mut log = SimLog::default();
    log.switches
        .extend([(ms(1.0), 0), (ms(2.0), 1), (ms(3.0), 0)]);

    assert_eq!(
        log.metrics(Duration::from_secs(30)).row_changes_per_minute,
        6.0
    );
    assert_eq!(log.metrics(Duration::ZERO).row_changes_per_minute, 0.0);
}

/// **Each round counts as a decision, with its time and its refusals.** Rounds of 2, 4
/// and 9 ms take 5 ms on average and 9 at worst, and their refused plans add up. The
/// decisions measured are the rounds: the governor's own are recorded apart.
#[test]
fn each_round_counts_as_a_decision_with_its_time_and_its_refusals() {
    let mut log = SimLog::default();
    log.decisions.push(decision(ms(50.0)));
    log.round(ms(2.0), 1);
    log.round(ms(9.0), 2);
    log.round(ms(4.0), 0);

    let metrics = log.metrics(ms(100.0));

    assert_eq!(metrics.decisions, 3);
    assert_eq!(metrics.decision_time_mean, ms(5.0));
    assert_eq!(metrics.decision_time_max, ms(9.0));
    assert_eq!(metrics.refusals, 3);
}
