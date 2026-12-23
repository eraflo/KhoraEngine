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

//! When the governor and the machine's pace may decide: never on frames that did
//! not see their last change.

use super::*;
use crate::dcc_context::HardwareState;
use crate::dcc_service::governing::{Governing, LastPaths};
use crate::frame_target::{Cadence, FrameTarget};
use crate::governor::GovernorConfig;

/// Frames over the setpoint in a row that make the governor lower at once.
const PANIC: usize = 3;

/// A display of 60 Hz.
fn hardware() -> HardwareState {
    HardwareState {
        display_hz: Some(60.0),
        ..HardwareState::default()
    }
}

/// A frame keeping the host busy `share` of `setpoint`.
fn frame(setpoint: Duration, share: f64) -> PerDevice<Option<Duration>> {
    PerDevice {
        cpu: Some(setpoint.mul_f64(share)),
        ..PerDevice::default()
    }
}

/// The last round left an agent above its floor, or none when `lever` is false.
fn round(lever: bool) -> LastPaths {
    LastPaths {
        lever,
        least: None,
        planned: None,
    }
}

/// A governing under the default tuning, aiming at one period of [`hardware`]'s
/// display, and that period.
fn aiming() -> (Governing, Duration) {
    let mut governing = Governing::new(GovernorConfig::default());
    let (cadence, _) = governing.aim(&hardware(), FrameTarget::Display);
    (governing, cadence.setpoint())
}

/// Shows `governing` frames half as long again as `setpoint`, then lets it decide.
///
/// They are as many as make it lower the multiplier wherever it may decide.
fn overrun(governing: &mut Governing, setpoint: Duration) -> Option<f32> {
    let frames = [frame(setpoint, 1.5); PANIC];
    for frame in &frames {
        governing.observe(frame, setpoint);
    }
    governing.decide(&frames, &round(true), setpoint)
}

/// **The first cadence is no change; another one is**, and the same one again
/// is none.
#[test]
fn the_first_cadence_is_no_change_and_another_one_is() {
    let mut governing = Governing::new(GovernorConfig::default());
    let periods = |target, periods| Cadence {
        periods,
        ..Cadence::of(&hardware(), target, 1)
    };

    let (display, half) = (FrameTarget::Display, FrameTarget::Rate(30.0));
    let aimed = governing.aim(&hardware(), display);
    assert_eq!(aimed, (periods(display, 1), false), "the first");
    let aimed = governing.aim(&hardware(), display);
    assert_eq!(aimed, (periods(display, 1), false), "the same again");
    let aimed = governing.aim(&hardware(), half);
    assert_eq!(aimed, (periods(half, 2), true), "another");
    let aimed = governing.aim(&hardware(), half);
    assert_eq!(aimed, (periods(half, 2), false), "that one again");
}

/// **A changed cadence waits for an epoch.** The first one waits for nothing.
#[test]
fn a_changed_cadence_waits_for_an_epoch() {
    let (mut governing, setpoint) = aiming();
    assert!(overrun(&mut governing, setpoint).is_some(), "the first");

    let (mut governing, _) = aiming();
    let (cadence, _) = governing.aim(&hardware(), FrameTarget::Rate(30.0));
    let setpoint = cadence.setpoint();
    assert_eq!(overrun(&mut governing, setpoint), None, "it waits");

    governing.lent_by(Epoch(1));
    assert!(overrun(&mut governing, setpoint).is_some(), "lent");
}

/// **Nothing is decided while a change of the multiplier waits.**
///
/// Frames over the setpoint lower it once. The same frames lower it no further
/// until an epoch lent the change, then once more; the frames run before the
/// lending say nothing of it.
#[test]
fn nothing_is_decided_while_a_change_waits_for_an_epoch() {
    let (mut governing, setpoint) = aiming();
    assert_eq!(governing.multiplier(), 1.0);

    let lowered = overrun(&mut governing, setpoint).expect("a first change");
    assert!(lowered < 1.0, "{lowered}");
    assert_eq!(governing.multiplier(), lowered);

    assert_eq!(overrun(&mut governing, setpoint), None, "it waits");
    assert_eq!(governing.multiplier(), lowered);

    governing.lent_by(Epoch(1));
    let before = governing.decide(&[], &round(true), setpoint);
    assert_eq!(before, None, "no frame ran since the lending");

    let again = overrun(&mut governing, setpoint).expect("a second change");
    assert!(again < lowered, "{again} under {lowered}");
}

/// **An epoch that lends no change forgets no frame.**
#[test]
fn an_epoch_lending_no_change_forgets_no_frame() {
    let (mut governing, setpoint) = aiming();
    let frames = [frame(setpoint, 1.5); PANIC];
    for frame in &frames {
        governing.observe(frame, setpoint);
    }

    governing.lent_by(Epoch(7));

    let decided = governing.decide(&frames, &round(true), setpoint);
    assert!(decided.is_some(), "on the frames run before the epoch");
    assert!(governing.counts(Epoch(6)), "no change to have missed");
}

/// **With no agent to lend to, a change waits for nothing.** The next frames are
/// decided on, whatever their epoch.
#[test]
fn with_no_agent_a_change_waits_for_nothing() {
    let (mut governing, setpoint) = aiming();
    let lowered = overrun(&mut governing, setpoint).expect("a first change");

    governing.no_agent();

    assert!(governing.counts(Epoch(1)));
    let again = overrun(&mut governing, setpoint).expect("a second change");
    assert!(again < lowered, "{again} under {lowered}");
}

/// **A frame of an epoch older than the last change does not count.**
///
/// Epoch 5 lent it: its frames count, and those after it, not epoch 4's. A
/// frame naming no epoch counts. Until the change is lent, every frame counts.
#[test]
fn a_frame_older_than_the_last_change_does_not_count() {
    let (mut governing, setpoint) = aiming();
    assert!(governing.counts(Epoch(1)), "before any change");
    overrun(&mut governing, setpoint).expect("a change");
    assert!(governing.counts(Epoch(4)), "before the change is lent");

    governing.lent_by(Epoch(5));

    assert!(!governing.counts(Epoch(4)));
    assert!(governing.counts(Epoch(5)));
    assert!(governing.counts(Epoch(6)));
    assert!(governing.counts(Epoch::default()), "it names no epoch");
}

/// **The end of a replay is told once, and leaves a change waiting.**
///
/// Nothing is decided under the replay, nor after it until an epoch is lent;
/// that epoch is the first whose frames count.
#[test]
fn the_end_of_a_replay_is_told_once_and_leaves_a_change_waiting() {
    let (mut governing, setpoint) = aiming();
    assert!(!governing.follow_replay(false), "none ran");
    assert!(!governing.follow_replay(true), "it starts");
    assert_eq!(overrun(&mut governing, setpoint), None, "under the replay");
    assert!(!governing.follow_replay(true), "it runs");

    assert!(governing.follow_replay(false), "it ended");
    assert!(!governing.follow_replay(false), "told once");
    assert_eq!(overrun(&mut governing, setpoint), None, "a change waits");

    governing.lent_by(Epoch(9));
    assert!(!governing.counts(Epoch(8)));
    assert!(overrun(&mut governing, setpoint).is_some(), "lent");
}

/// **A pace that changes stands in for the multiplier.**
///
/// Every agent is at its floor and the frames stay late: the multiplier holds,
/// and the next cadence aimed for is one period longer, a change that waits for
/// an epoch. Only then is there a shorter frame to ask the least of: 0.3 of it,
/// the governor's lowest multiplier.
#[test]
fn a_pace_that_changes_stands_in_for_the_multiplier() {
    let (mut governing, period) = aiming();
    assert_eq!(governing.least_target(period), None, "at one period");
    // Half a second of late frames: the estimate has settled.
    let frames = [frame(period, 1.5); 20];
    for frame in &frames {
        governing.observe(frame, period);
    }

    assert_eq!(governing.decide(&frames, &round(false), period), None);
    assert_eq!(governing.multiplier(), 1.0);

    let (cadence, changed) = governing.aim(&hardware(), FrameTarget::Display);
    assert_eq!((cadence.periods, changed), (2, true));
    assert_eq!(
        overrun(&mut governing, cadence.setpoint()),
        None,
        "it waits"
    );
    let least = governing.least_target(period).expect("a shorter frame");
    let expected = period.mul_f64(0.3);
    assert!(
        least.abs_diff(expected) < Duration::from_micros(1),
        "{least:?}, not {expected:?}"
    );
}

/// **A pace that changes leaves no change waiting by itself.**
///
/// The cadence it moves is aimed for at the next tick, and is what waits. An
/// epoch opened before then lends nothing of it: the frames of the epochs
/// before still count, until one lends the new cadence.
#[test]
fn a_pace_that_changes_leaves_no_change_waiting_by_itself() {
    let (mut governing, period) = aiming();
    let frames = [frame(period, 1.5); 20];
    for frame in &frames {
        governing.observe(frame, period);
    }
    assert_eq!(governing.decide(&frames, &round(false), period), None);

    governing.lent_by(Epoch(5));
    assert!(governing.counts(Epoch(4)), "epoch 5 lent no change");

    let (cadence, changed) = governing.aim(&hardware(), FrameTarget::Display);
    assert_eq!((cadence.periods, changed), (2, true), "the pace changed");
    governing.lent_by(Epoch(6));
    assert!(!governing.counts(Epoch(5)), "epoch 6 lent the cadence");
}

/// **A multiplier has moved only from the one last issued.** Before any epoch
/// none was, so none has moved; after one, a move either way counts, and a
/// rounding does not.
#[test]
fn a_multiplier_moves_only_from_the_one_last_issued() {
    let mut governing = Governing::new(GovernorConfig::default());
    assert!(!governing.moved_from_issued(1.0));
    assert!(!governing.moved_from_issued(0.3), "before any epoch");

    governing.issued(0.7);

    assert!(!governing.moved_from_issued(0.7));
    assert!(!governing.moved_from_issued(0.7 + MULTIPLIER_EPSILON / 2.0));
    assert!(governing.moved_from_issued(0.68), "lowered");
    assert!(governing.moved_from_issued(0.72), "raised");
}
