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

//! The journal the DCC keeps while its decisions are recorded: which epochs it
//! holds, and which recording they belong to.

use super::*;
use crate::dcc_service::recording::Recording;
use khora_core::agent::gorna::DecisionTrace;
use std::time::Instant;

/// The journal entry of epoch `n`, nothing lent.
fn entry(n: u64) -> EpochRecord {
    record(allocation(n, Trigger::Refresh, Vec::new()))
}

/// The epochs `trace` holds, in its order.
fn held(trace: &DecisionTrace) -> Vec<u64> {
    (trace.epochs.iter())
        .map(|record| record.decision.allocation.epoch.0)
        .collect()
}

/// How many ticks an epoch lasts at least here: long enough for a test to act
/// within one.
const EPOCH_TICKS: u32 = 40;

/// A started DCC recording its rounds, its first one open; no refresh follows.
fn after_the_first_round() -> DccService {
    let (mut dcc, rx) = recording(DccConfig {
        min_epoch_ticks: EPOCH_TICKS,
        refresh_every_ticks: 0,
        ..DccConfig::default()
    });
    let (agent, _ear) = Speaker::with_ear("renderer", Duration::from_millis(2));
    dcc.register_agent(agent, 1.0);
    dcc.start(rx);
    assert!(wait_for(3, || !records(&dcc).is_empty()), "the first round");
    dcc
}

/// Reports `count` frames of `ms` milliseconds run under `epoch`.
fn frames_of(dcc: &DccService, count: usize, ms: f64, epoch: Epoch) {
    let tx = dcc.event_sender();
    for _ in 0..count {
        let frame = FrameReport {
            epoch,
            ..frame_report(ms, None)
        };
        tx.send(TelemetryEvent::FrameReport(frame))
            .expect("the DCC listens");
    }
}

/// **A recording keeps only the epochs of its own run.**
///
/// A round opened under a recording is journaled once it is decided. The
/// recording then still runs and keeps it, or was stopped, or stopped and
/// started again, and keeps nothing of it: the trace a stop returned, and the
/// one a start emptied, are left as they were.
#[test]
fn a_recording_keeps_only_the_epochs_of_its_own_run() {
    let began = Instant::now();
    let again = began + Duration::from_millis(1);
    let mut recording = Recording::default();
    assert!(!recording.push(began, entry(1)), "none runs yet");
    assert!(held(recording.trace()).is_empty());

    recording.start(began);
    assert_eq!(recording.since(), Some(began));
    assert!(recording.push(began, entry(2)));
    assert!(recording.push(began, entry(3)));
    assert_eq!(held(recording.trace()), [2, 3], "its own epochs, in order");

    recording.stop();
    assert_eq!(recording.since(), None);
    assert!(!recording.push(began, entry(4)), "stopped since");
    assert_eq!(held(recording.trace()), [2, 3]);

    recording.start(again);
    assert!(!recording.push(began, entry(5)), "started again since");
    assert!(held(recording.trace()).is_empty());
    assert!(recording.push(again, entry(6)), "the one that runs");
    assert_eq!(held(recording.trace()), [6]);
}

/// **Starting a recording empties the one before**, stopped or still running.
#[test]
fn starting_a_recording_empties_the_one_before() {
    let mut now = Instant::now();
    for stopped in [true, false] {
        let mut recording = Recording::default();
        recording.start(now);
        recording.push(now, entry(1));
        assert_eq!(held(recording.trace()), [1]);
        if stopped {
            recording.stop();
        }

        now += Duration::from_millis(1);
        recording.start(now);

        assert_eq!(recording.since(), Some(now), "stopped first: {stopped}");
        assert!(
            held(recording.trace()).is_empty(),
            "stopped first: {stopped}"
        );
    }
}

/// **A stopped recording still gives its trace**, the one the stop returned, and
/// a second stop returns it again.
#[test]
fn a_stopped_recording_still_gives_its_trace() {
    let began = Instant::now();
    let mut recording = Recording::default();
    recording.start(began);
    recording.push(began, entry(1));
    recording.push(began, entry(2));

    let trace = recording.stop();

    assert_eq!(held(&trace), [1, 2]);
    assert_eq!(recording.trace(), &trace);
    assert_eq!(recording.stop(), trace);
}

/// **The epochs opened after a recording stopped are not in its trace.**
///
/// The decisions of a running DCC are recorded through its first round, then no
/// more. A mode set on the renderer opens another round, seen through the last
/// decision published: the trace is still the one the stop returned.
#[test]
fn an_epoch_opened_after_the_recording_stopped_is_not_in_its_trace() {
    let (mut dcc, rx) = recording(DccConfig {
        min_epoch_ticks: 1,
        refresh_every_ticks: 0,
        ..DccConfig::default()
    });
    let (agent, _ear) = Speaker::with_ear("renderer", Duration::from_millis(2));
    dcc.register_agent(agent, 1.0);
    dcc.start(rx);
    assert!(wait_for(3, || opened_by(&dcc, Trigger::Initial)));

    let trace = dcc.stop_decision_recording();
    dcc.set_adaptation_mode(AgentId::new("renderer"), AdaptationMode::Stable);
    let watch = dcc.decision_watch();
    let opened = wait_for(3, || {
        (watch.latest())
            .is_some_and(|view| view.decision.allocation.trigger == Trigger::PolicyChanged)
    });
    dcc.stop();

    assert!(opened, "the mode opened a round");
    assert_eq!(held(&trace).len(), 1, "the first round alone");
    assert_eq!(dcc.recorded_decisions(), trace);
}

/// **An epoch's entry judges the frames by what they ran under.**
///
/// The first round shares 16.7 ms; then the application aims for 33.3. Four
/// frames of 25 ms run before the round that lends it: its entry counts all four
/// over the 16.7 ms they ran under, and holds the envelopes that round opened
/// with, not those it lends.
#[test]
fn an_epochs_entry_judges_the_frames_by_what_they_ran_under() {
    let mut dcc = after_the_first_round();
    dcc.set_frame_target(FrameTarget::Rate(30.0));
    frames_of(&dcc, 4, 25.0, Epoch::default());

    let opened = wait_for(3, || records(&dcc).len() >= 2);
    dcc.stop();

    assert!(opened, "the new target opens a round");
    let recorded = records(&dcc);
    let (first, second) = (&recorded[0], &recorded[1]);
    let targets = [first.decision.target, second.decision.target].map(|target| target.as_millis());
    assert_eq!(targets, [16, 33]);
    let frames = second.frames;
    assert_eq!((frames.count, frames.over_target), (4, 4), "{frames:?}");
    assert_eq!(second.in_force, first.decision.allocation.envelopes);
    assert_ne!(second.in_force, second.decision.allocation.envelopes);
}

/// **A frame of an older epoch is still journaled.**
///
/// The second round lends a new cadence: a frame of the first epoch says nothing
/// of it to the governor. It ran all the same, and the third round's entry counts
/// it beside those of the second epoch.
#[test]
fn a_frame_of_an_older_epoch_is_still_journaled() {
    let mut dcc = after_the_first_round();
    dcc.set_frame_target(FrameTarget::Rate(30.0));
    assert!(wait_for(3, || records(&dcc).len() >= 2), "a second round");
    let [older, newer] = [0, 1].map(|at| records(&dcc)[at].decision.allocation.epoch);

    frames_of(&dcc, 3, 10.0, older);
    frames_of(&dcc, 2, 10.0, newer);
    dcc.set_adaptation_mode(AgentId::new("renderer"), AdaptationMode::Stable);
    let opened = wait_for(3, || records(&dcc).len() >= 3);
    dcc.stop();

    assert!(opened, "the mode opens a third round");
    let third = &records(&dcc)[2];
    assert_eq!(third.frames.count, 5, "{:?}", third.frames);
}

/// **The frames of a replay are in no live epoch's entry.**
///
/// Twelve frames ran before the only epoch of a trace is lent again, and none
/// after: the live round that follows the replay sums up no frame.
#[test]
fn the_frames_of_a_replay_are_in_no_live_epochs_entry() {
    let (mut dcc, rx) = recording(DccConfig::default());
    let (agent, _ear) = Speaker::with_ear("renderer", Duration::from_millis(2));
    dcc.register_agent(agent, 1.0);
    frames_of(&dcc, 12, 10.0, Epoch::default());
    dcc.replay_decisions(DecisionTrace {
        epochs: vec![entry(1)],
    });
    dcc.start(rx);

    let live = wait_for(3, || !records(&dcc).is_empty());
    dcc.stop();

    assert!(live, "a live round follows the replay");
    let first = &records(&dcc)[0];
    assert_eq!(first.frames.count, 0, "{:?}", first.frames);
}
