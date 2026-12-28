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

//! The script lane under a slice smaller than one stretch of code.
//!
//! The VM suspends for fuel only at a safepoint, and pays for the code between
//! two of them even when it costs more than the fuel it was handed, so
//! `run_counting` can report more than it was given — never more than the fuel
//! plus the program's longest stretch. Every caller that subtracts what was
//! spent from what it gave has to survive that.

use khora_core::ecs::entity::EntityId;
use khora_core::script::{EventQueue, ScriptEvent, ScriptValue};
use khora_data::flow::{ScriptInstance, ScriptProgram, ScriptView};
use khora_lanes::script::{run_behaviors, ScriptRuntime};
use khora_script::arena::Persisted;
use khora_script::vm::{Program, Value};
use khora_script::{check, compile, ergon_fn, lex, parse, Host};

/// A native that costs more than a whole frame's fuel in the tests below.
#[ergon_fn(name = "LaneCostly", cost = 50)]
fn lane_costly() -> f32 {
    3.0
}

const MODULE: &str = "overdraft.erg";

fn build(source: &str) -> Program {
    let lexed = lex(source);
    assert!(lexed.diagnostics.is_empty(), "{:?}", lexed.diagnostics);
    let parsed = parse(lexed.tokens);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let checked = check(&parsed.module);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let compiled = compile(&parsed.module);
    assert!(
        compiled.diagnostics.is_empty(),
        "{:?}",
        compiled.diagnostics
    );
    compiled.program
}

fn subject() -> EntityId {
    EntityId {
        index: 0,
        generation: 1,
    }
}

fn view_of(behavior: &str) -> ScriptView {
    ScriptView {
        left_scope: Vec::new(),
        fixed_steps: 0,
        fixed_delta_seconds: 0.0,
        resumed: false,
        starts_over: false,
        delta_seconds: 0.0,
        input: Default::default(),
        components: Default::default(),
        programs: vec![ScriptProgram {
            module: MODULE.to_owned(),
            behavior: behavior.to_owned(),
        }],
        instances: vec![ScriptInstance {
            entity: subject(),
            program: 0,
            arrival: None,
            translation: khora_core::math::Vec3::ZERO,
            rotation: khora_core::math::Quaternion::IDENTITY,
            scale: khora_core::math::Vec3::ONE,
            row: Vec::new(),
        }],
    }
}

fn runtime_of(source: &str) -> ScriptRuntime {
    let mut runtime = ScriptRuntime::new();
    runtime.add_program(MODULE, build(source));
    runtime
}

/// **Overdraft in `OnSpawn`.** A behavior whose `OnSpawn` opens with a call
/// costing more than the frame's fuel: the call is paid for past the slice,
/// `run_counting` reports 50 for a slice of 1, and the turn then hands what
/// follows `fuel - spent` — an unchecked subtraction would underflow.
/// Debug: panics. Release: wraps to ~`u64::MAX` fuel for `Update`.
#[test]
fn a_frame_smaller_than_on_spawns_first_call_does_not_panic() {
    let source = "behavior Costly {
                      float d = 0.0;
                      void OnSpawn() { d = LaneCostly(); }
                      void Update(float dt) { }
                  }";
    let longest = build(source).max_overdraft();
    let mut runtime = runtime_of(source);
    let mut host = Host::new();

    let report = run_behaviors(
        &view_of("Costly"),
        &EventQueue::new(),
        &mut runtime,
        &mut host,
        1,
    );

    // Whatever the lane decides, it must not bill more than the program's
    // longest stretch past the frame, and it must not panic getting there.
    assert!(
        longest >= 50,
        "`OnSpawn`'s call is part of a stretch: {longest}"
    );
    assert!(
        report.spent <= 1 + longest,
        "overspent by more than the longest stretch ({longest}): {}",
        report.spent
    );
}

/// **A behavior first seen in a one-fuel frame still has its defaults.** A
/// fresh instance's fields are its layout's data, seeded before its first turn
/// and paid for with no fuel, so a tiny slice cannot leave a field without a
/// value — and the first `health -= …` does not fault on it.
#[test]
fn a_behavior_first_seen_in_a_starved_frame_has_its_defaults() {
    let source = "behavior Guard {
                      int health = 100;
                      on Damaged(int amount) { health -= amount; }
                  }
                  event Damaged(int amount);";
    let mut runtime = runtime_of(source);
    let mut host = Host::new();

    run_behaviors(
        &view_of("Guard"),
        &EventQueue::new(),
        &mut runtime,
        &mut host,
        1,
    );
    let mut events = EventQueue::new();
    events.push(ScriptEvent::new(subject(), "Damaged").with(ScriptValue::Int(30)));
    let report = run_behaviors(
        &view_of("Guard"),
        &events,
        &mut runtime,
        &mut host,
        u64::MAX,
    );

    let health = match runtime
        .peek(subject(), "Guard")
        .and_then(|i| i.fields.get(0))
    {
        Some(Persisted::Scalar(value)) => Some(*value),
        _ => None,
    };
    assert_eq!(
        (report.faulted, health),
        (0, Some(Value::Int(70))),
        "a behavior first seen in a one-fuel frame must still get its defaults"
    );
}

/// **A handler cut short by fuel runs twice.** The turn keeps the suspended
/// handler's machine (`deliver` hands back every suspended machine, fuel or
/// `await`) *and* reports the event undelivered, because `delivered` counts only
/// finished handlers. Next frame the machine finishes the handler, then the
/// re-queued event runs it again: one `Damaged(30)` costs 60 health.
///
/// Not introduced by the overdraft; any slice that ends inside a handler does
/// it. The handler has two statements so a slice of one stops it at the
/// second's start — a safepoint — with the hit applied and not yet counted.
#[test]
fn a_handler_cut_short_by_fuel_is_not_delivered_twice() {
    let source = "behavior Guard {
                      int health = 100;
                      int hits = 0;
                      on Damaged(int amount) { health -= amount; hits += 1; }
                  }
                  event Damaged(int amount);";
    let mut runtime = runtime_of(source);
    let mut host = Host::new();
    let view = view_of("Guard");

    // Spawned, with nothing to hear.
    run_behaviors(&view, &EventQueue::new(), &mut runtime, &mut host, u64::MAX);

    // One hit, and fuel for part of its handler.
    let mut events = EventQueue::new();
    events.push(ScriptEvent::new(subject(), "Damaged").with(ScriptValue::Int(30)));
    let cut = run_behaviors(&view, &events, &mut runtime, &mut host, 1);
    assert!(
        runtime
            .peek(subject(), "Guard")
            .is_some_and(|instance| instance.pending.is_some()),
        "the slice ended inside the handler"
    );

    // The next frame gets back what the lane said it did not deliver.
    let _ = run_behaviors(&view, &cut.undelivered, &mut runtime, &mut host, u64::MAX);

    let field = |slot: usize| match runtime
        .peek(subject(), "Guard")
        .and_then(|i| i.fields.get(slot))
    {
        Some(Persisted::Scalar(value)) => Some(*value),
        _ => None,
    };
    assert_eq!(
        (field(0), field(1)),
        (Some(Value::Int(70)), Some(Value::Int(1))),
        "one hit of 30, applied once and counted once"
    );
}

/// **The same accounting, with an `await` instead of fuel.** A handler that
/// awaits is kept as a pending machine *and* its event is put back, so once the
/// wait ends the event is delivered again, the handler awaits again, and one
/// `Spotted` attacks forever.
#[test]
fn an_awaiting_handler_is_not_delivered_again() {
    let source = "behavior Guard {
                      int fired = 0;
                      async void Attack() {
                          await 1.0s;
                          fired += 1;
                      }
                      on Spotted(int by) { Attack(); }
                  }
                  event Spotted(int by);";
    let mut runtime = runtime_of(source);
    let mut host = Host::new();
    let mut view = view_of("Guard");
    view.delta_seconds = 0.5;

    let mut inbox = EventQueue::new();
    inbox.push(ScriptEvent::new(subject(), "Spotted").with(ScriptValue::Int(1)));
    for _ in 0..10 {
        let report = run_behaviors(&view, &inbox, &mut runtime, &mut host, u64::MAX);
        inbox = report.undelivered;
    }

    let fired = match runtime
        .peek(subject(), "Guard")
        .and_then(|i| i.fields.get(0))
    {
        Some(Persisted::Scalar(value)) => Some(*value),
        _ => None,
    };
    assert_eq!(fired, Some(Value::Int(1)), "one `Spotted`, one attack");
}

/// **A timer that comes due in a starved turn is spent, not deferred.**
/// `tick_timers` runs the body with what is left and rearms the schedule
/// whether or not the body finished; the suspended machine is dropped. A frame
/// short of fuel therefore loses the tick (or half-runs the body) instead of
/// running it late.
///
/// Not introduced by the overdraft; any slice that ends inside a timer body does it.
#[test]
fn a_timer_due_in_a_starved_frame_fires_late_not_never() {
    let source = "behavior Ticker {
                      int count = 0;
                      every 0.5s { count += 1; }
                  }";
    let mut runtime = runtime_of(source);
    let mut host = Host::new();
    let mut view = view_of("Ticker");

    // Spawned, the schedule armed.
    run_behaviors(&view, &EventQueue::new(), &mut runtime, &mut host, u64::MAX);

    // The interval elapses in a frame with one unit of fuel.
    view.delta_seconds = 0.5;
    run_behaviors(&view, &EventQueue::new(), &mut runtime, &mut host, 1);

    // The next frame has all the fuel it wants, and little time passes.
    view.delta_seconds = 0.01;
    run_behaviors(&view, &EventQueue::new(), &mut runtime, &mut host, u64::MAX);

    let count = match runtime
        .peek(subject(), "Ticker")
        .and_then(|i| i.fields.get(0))
    {
        Some(Persisted::Scalar(value)) => Some(*value),
        _ => None,
    };
    assert_eq!(count, Some(Value::Int(1)), "the tick is late, not lost");
}
