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

//! An instance's weight in a frame: the share of frames it takes a turn in,
//! and how much of the frame's turns are `[Critical]`.

use khora_core::script::{EventQueue, RecordedFault};
use khora_data::flow::{ScriptProgram, ScriptView};
use khora_script::native::Host;

use super::{entity, runtime_of, view_of, MODULE};
use crate::script::{budget::levels, run_behaviors, ScriptRuntime};

/// A 60 Hz frame, in seconds.
const FRAME: f32 = 1.0 / 60.0;

/// A `[Critical]` `Vital` and a `Slow` that runs at 10 Hz.
const CREW: &str = "[Critical]
behavior Vital { int n = 0; void Update(float dt) { n += 1; } }
[Rate(10hz)]
behavior Slow { int n = 0; void Update(float dt) { n += 1; } }";

/// A 60 Hz frame of one `Vital`, entity 0, and six `Slow`s.
fn crew_view() -> ScriptView {
    let mut view: ScriptView = view_of(7);
    view.delta_seconds = FRAME;
    view.programs = ["Vital", "Slow"]
        .into_iter()
        .map(|behavior| ScriptProgram {
            module: MODULE.to_owned(),
            behavior: behavior.to_owned(),
        })
        .collect();
    for (index, instance) in view.instances.iter_mut().enumerate() {
        instance.program = u32::from(index > 0);
    }
    view
}

/// A runtime that has seen one `Vital` and six `Slow`s for a frame.
fn crew() -> ScriptRuntime {
    let mut runtime = runtime_of(CREW);
    run_behaviors(
        &crew_view(),
        &EventQueue::new(),
        &mut runtime,
        &mut Host::new(),
        u64::MAX,
    );
    assert_eq!(runtime.instance_count(), 7, "set-up: every instance seen");
    runtime
}

/// **A rate-limited instance weighs the share of frames it runs.** `Vital`
/// has no rate and weighs one; each `Slow` at 10 Hz runs a sixth of the 60 Hz
/// frames and weighs a sixth.
#[test]
fn weighted_instances_count_a_rate_limited_one_by_its_share_of_frames() {
    let weighted = crew().weighted_instances(FRAME);
    assert!((weighted - 2.0).abs() < 1e-4, "1 + 6 × 1/6, got {weighted}");
}

/// **The critical share is the critical instances' part of the weighted
/// turns.** `Vital` weighs one of the crew's two: half the frame's turns
/// are critical. A runtime with no instance has no critical share.
#[test]
fn critical_share_is_the_critical_part_of_the_weighted_instances() {
    let share = crew().critical_share(FRAME);
    assert!(
        (share - 0.5).abs() < 1e-4,
        "one critical of two, got {share}"
    );
    assert_eq!(ScriptRuntime::new().critical_share(FRAME), 0.0);
}

/// **An instance its fault disabled weighs nothing**: it takes no turn, so no
/// fuel is asked for it and the critical share is not its, whether its turn
/// was measured before it faulted or not.
#[test]
fn a_faulted_instance_asks_for_no_fuel_and_has_no_critical_share() {
    let mut runtime = crew();
    let before = levels::need(&runtime, &crew_view());
    assert!(before.critical > 0, "set-up: `Vital` was priced");
    assert!(before.critical_share > 0.0, "set-up: and weighed");

    runtime.instance(entity(0), "Vital").fault = Some(RecordedFault {
        fingerprint: 7,
        reason: "divided by zero".to_owned(),
    });

    let demand = runtime.demand(FRAME);
    assert_eq!(demand.critical, 0, "the one critical instance faulted");
    assert_eq!(runtime.critical_share(FRAME), 0.0);
    let need = levels::need(&runtime, &crew_view());
    assert_eq!(need.critical, 0, "nor does the view price it");
    assert_eq!(need.critical_share, 0.0, "nor weigh it");
}

/// **A faulted instance prices no other**, and leaves no price unmeasured:
/// the turn it finished before its fault is not its behavior's mean, and a
/// turn it never finished is not awaited.
#[test]
fn a_faulted_instance_neither_measures_its_behavior_nor_is_waited_for() {
    let fault = || {
        Some(RecordedFault {
            fingerprint: 7,
            reason: "divided by zero".to_owned(),
        })
    };
    let mut runtime = runtime_of("behavior Guard { }");
    for (index, full_turn) in [(0, Some(40)), (1, None)] {
        let instance = runtime.instance(entity(index), "Guard");
        instance.module = MODULE.to_owned();
        instance.cost.full_turn = full_turn;
    }
    assert!(
        runtime.demand_is_measured(),
        "set-up: the second is priced at what the first measured"
    );

    runtime.instance(entity(0), "Guard").fault = fault();
    assert!(
        !runtime.demand_is_measured(),
        "the faulted one's turn measures nothing for the second"
    );

    runtime.instance(entity(1), "Guard").fault = fault();
    assert!(
        runtime.demand_is_measured(),
        "with both faulted, no price is awaited"
    );
}
