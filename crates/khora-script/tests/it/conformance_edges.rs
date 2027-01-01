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

//! The conformance suite and the fuel overdraft at their edges.

use crate::support::{build, run_sliced, start};
use khora_script::vm::{Run, SiteKind, Suspension, Value};
use khora_script::{ergon_fn, Host};

/// A call that costs more than a small slice.
#[ergon_fn(name = "Costly", cost = 50)]
fn costly() -> f32 {
    3.0
}

// ─── The overdraft ──────────────────────────────────────────────────────────

/// Coverage: the overdraft runs to the next safepoint, is paid in full and
/// reported in full — the next statement waits for the next run.
#[test]
fn an_overdraft_runs_to_the_next_safepoint_and_is_reported_in_full() {
    let program = build("fn float Main() { float a = Costly(); return a; }");
    let mut machine = start(&program, "Main", &[]);
    let mut host = Host::new();

    let (run, spent) = machine.run_counting(&program, &mut host, 1);
    assert_eq!(
        run,
        Run::Suspended(Suspension::OutOfFuel),
        "the second statement waits for the next run"
    );
    assert!(
        spent >= 50,
        "the call is paid past the slice, and the run reports what it cost: {spent}"
    );
    assert!(
        spent <= 1 + program.max_overdraft(),
        "never more than the longest stretch past the slice ({}): {spent}",
        program.max_overdraft()
    );
    let main = program.function("Main").expect("Main exists");
    assert!(
        main.sites
            .iter()
            .any(|site| site.kind == SiteKind::Statement
                && site.pc as usize == machine.program_counter()),
        "stopped at the start of `return a;`, pc {}: {:?}",
        machine.program_counter(),
        main.sites
    );

    assert_eq!(
        machine.run_counting(&program, &mut host, 1).0,
        Run::Completed
    );
    assert_eq!(machine.result(), Value::Float(3.0));
}

/// Coverage: zero fuel is not a slice smaller than an instruction — it runs
/// nothing, even when the next instruction is the expensive one.
#[test]
fn zero_fuel_never_overdraws() {
    let program = build("fn float Main() { return Costly(); }");
    let mut machine = start(&program, "Main", &[]);

    assert_eq!(
        machine.run_counting(&program, &mut Host::new(), 0),
        (Run::Suspended(Suspension::OutOfFuel), 0)
    );
    assert_eq!(machine.program_counter(), 0);
}

/// Coverage: slicing changes when work happens, never how much it costs. The
/// sum `run_counting` reports over any slicing equals one unsliced run — the
/// number the script lane's budget accounting is built on.
#[test]
fn slicing_never_changes_what_a_run_costs() {
    let program = build(
        "fn float Main() {
             float total = 0.0;
             for (int i = 0; i < 4; i = i + 1) { total = total + Costly(); }
             return total;
         }",
    );
    let (whole, cost) = run_sliced(&program, "Main", &[], u64::MAX);
    assert_eq!(whole, Value::Float(12.0));

    for slice in 1..=120 {
        assert_eq!(
            run_sliced(&program, "Main", &[], slice),
            (whole, cost),
            "a slice of {slice}"
        );
    }
}

// ─── The suite's rows ───────────────────────────────────────────────────────

/// Coverage: the shipped rows "`&&` short-circuits" and "`||` short-circuits"
/// (`false && true`, `true || false`) give the same answer under eager
/// evaluation. Only a right-hand side that would fault tells the two apart.
#[test]
fn logical_operators_really_short_circuit() {
    let program = build(
        "fn bool And() { int zero = 0; return false && 1 / zero == 0; }
         fn bool Or() { int zero = 0; return true || 1 / zero == 0; }",
    );
    assert_eq!(
        run_sliced(&program, "And", &[], u64::MAX).0,
        Value::Bool(false)
    );
    assert_eq!(
        run_sliced(&program, "Or", &[], u64::MAX).0,
        Value::Bool(true)
    );
}
