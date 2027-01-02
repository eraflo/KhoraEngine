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

//! How the running DCC follows the display and the application's frame rate,
//! and lengthens the frame of a machine late at its floor.

use super::*;
use crate::frame_target::FrameTarget;

/// A period of a 60 Hz display, in milliseconds.
const AT_60_HZ: f64 = 1_000.0 / 60.0;
/// A period of a 144 Hz display, in milliseconds.
const AT_144_HZ: f64 = 1_000.0 / 144.0;

/// Whether `time` is `ms` milliseconds, to a hundredth.
fn is_ms(time: Duration, ms: f64) -> bool {
    (time.as_secs_f64() * 1_000.0 - ms).abs() < 0.01
}

/// Whether the DCC aims for `ms` milliseconds.
fn aims_for(dcc: &DccService, ms: f64) -> bool {
    is_ms(dcc.get_context().setpoint, ms)
}

/// A recording DCC that never refreshes, its one agent offering a 1 ms floor
/// and an 8 ms upgrade: what opens a round is what the test does.
fn quiet() -> (DccService, Receiver<TelemetryEvent>) {
    let (dcc, rx) = recording(DccConfig {
        refresh_every_ticks: 0,
        ..Default::default()
    });
    let (agent, _ear) = Speaker::with_upgrade(
        "renderer",
        Duration::from_millis(1),
        Duration::from_millis(8),
    );
    dcc.register_agent(agent, 1.0);
    (dcc, rx)
}

/// The target of the first round opened after the first `count`, and what opened
/// it, if one opens within three seconds.
fn next_round(dcc: &DccService, count: usize) -> Option<(Duration, Trigger)> {
    wait_for(3, || records(dcc).len() > count);
    records(dcc)
        .get(count)
        .map(|record| (record.decision.target, record.decision.allocation.trigger))
}

/// **Moving to another display opens a round.**
///
/// From 144 Hz to 60, the setpoint goes from 6.94 to 16.67 ms and a round opens
/// at it, by `Trigger::FrameTarget`. Frames of 14 ms hold the multiplier
/// there. Back on the 144 Hz display they would be twice the setpoint: the
/// round opens at the whole 6.94 ms and the multiplier holds, since the
/// governor's estimate starts again and no frame has run at the new setpoint.
#[test]
fn moving_to_another_display_opens_a_round() {
    let (mut dcc, rx) = quiet();
    dcc.set_display_hz(Some(144.0));
    let tx = dcc.event_sender();
    dcc.start(rx);
    let (first, _) = next_round(&dcc, 0).expect("the first round");
    assert!(
        is_ms(first, AT_144_HZ),
        "the first round aims for {first:?}"
    );
    assert!(aims_for(&dcc, AT_144_HZ));

    let rounds = records(&dcc).len();
    dcc.set_display_hz(Some(60.0));
    let (slower, opened_by) = next_round(&dcc, rounds).expect("the move opens a round");
    assert!(is_ms(slower, AT_60_HZ), "the round aims for {slower:?}");
    assert_eq!(opened_by, Trigger::FrameTarget);
    assert!(aims_for(&dcc, AT_60_HZ));

    for _ in 0..40 {
        tx.send(TelemetryEvent::FrameReport(frame_report(14.0, Some(4.0))))
            .expect("the DCC listens");
    }
    // The GPU's load is read from the frames: once known, they were ingested.
    assert!(wait_for(3, || dcc
        .get_context()
        .hardware
        .gpu_load
        .is_some()));
    thread::sleep(Duration::from_millis(100));
    assert_eq!(dcc.get_context().global_budget_multiplier, 1.0);

    let rounds = records(&dcc).len();
    dcc.set_display_hz(Some(144.0));
    let (faster, _) = next_round(&dcc, rounds).expect("the move back opens a round");
    thread::sleep(Duration::from_millis(100));
    let multiplier = dcc.get_context().global_budget_multiplier;
    dcc.stop();

    assert!(
        is_ms(faster, AT_144_HZ),
        "frames of the other display lowered the target to {faster:?}"
    );
    assert_eq!(multiplier, 1.0, "no frame ran at the new setpoint");
}

/// **A frame rate the application sets opens a round.**
///
/// The display unknown, the DCC aims for 16.67 ms; asked for 30 frames a
/// second, it opens a round at 33.33 ms, and back on the display's rate one at
/// 16.67 ms, both by `Trigger::FrameTarget`.
#[test]
fn a_frame_rate_the_application_sets_opens_a_round() {
    let (mut dcc, rx) = quiet();
    dcc.start(rx);
    let (first, _) = next_round(&dcc, 0).expect("the first round");
    assert!(is_ms(first, AT_60_HZ), "the first round aims for {first:?}");

    let rounds = records(&dcc).len();
    dcc.set_frame_target(FrameTarget::Rate(30.0));
    let (capped, opened_by) = next_round(&dcc, rounds).expect("the rate opens a round");
    assert!(is_ms(capped, 2.0 * AT_60_HZ), "aims for {capped:?}");
    assert_eq!(opened_by, Trigger::FrameTarget);
    assert!(aims_for(&dcc, 2.0 * AT_60_HZ));

    let rounds = records(&dcc).len();
    dcc.set_frame_target(FrameTarget::Display);
    let (back, opened_by) = next_round(&dcc, rounds).expect("the display's rate opens a round");
    dcc.stop();
    assert!(is_ms(back, AT_60_HZ), "aims for {back:?}");
    assert_eq!(opened_by, Trigger::FrameTarget);
}

/// **A replay moves no pace.**
///
/// Under a replay whose epochs leave no lever, frames of 40 ms — late, every
/// agent at its floor — leave the setpoint at one period: the envelopes were
/// decided when they were recorded. The replay stopped, the same frames
/// lengthen it.
#[test]
fn a_replay_moves_no_pace() {
    let (mut dcc, rx) = recording(DccConfig::default());
    let (agent, _ear) = Speaker::with_ear("renderer", Duration::from_millis(2));
    dcc.register_agent(agent, 1.0);
    // Ten seconds of epochs, one a tick: the replay outlasts the frames.
    let epochs: Vec<EpochRecord> = (1..=1_000)
        .map(|epoch| {
            record(allocation(
                epoch,
                Trigger::Refresh,
                vec![(AgentId::new("renderer"), cpu_envelope(2_000))],
            ))
        })
        .collect();
    dcc.replay_decisions(DecisionTrace { epochs });
    let tx = dcc.event_sender();
    dcc.start(rx);

    let mut longest = dcc.get_context().setpoint;
    for _ in 0..100 {
        burst(&tx, 3, 40.0);
        thread::sleep(Duration::from_millis(10));
        longest = longest.max(dcc.get_context().setpoint);
    }
    let outlasted = dcc.is_replaying();
    dcc.stop_replay();
    let lengthened = wait_for(5, || {
        burst(&tx, 3, 40.0);
        dcc.get_context().setpoint > Duration::from_millis(20)
    });
    dcc.stop();

    assert!(outlasted, "the replay lasts as long as the frames");
    assert!(
        is_ms(longest, AT_60_HZ),
        "a frame of the replay lengthened the setpoint to {longest:?}"
    );
    assert!(
        lengthened,
        "live, the same frames take the machine to a longer frame"
    );
}
