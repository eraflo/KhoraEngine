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
        .map(|record| record.allocation.epoch.0)
        .collect()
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
        (watch.latest()).is_some_and(|view| view.trigger == Trigger::PolicyChanged)
    });
    dcc.stop();

    assert!(opened, "the mode opened a round");
    assert_eq!(held(&trace).len(), 1, "the first round alone");
    assert_eq!(dcc.recorded_decisions(), trace);
}
