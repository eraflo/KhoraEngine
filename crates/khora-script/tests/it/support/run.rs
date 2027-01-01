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

//! Running a program: to its end, slice by slice, or up to an `await`.

use khora_core::script::WorldCommand;
use khora_script::arena::Object;
use khora_script::dispatch::resolve_member;
use khora_script::vm::Fault;
use khora_script::{Host, Machine, Program, Run, Suspension, Value};

use super::{instance, SUBJECT};

/// The fuel past which a body is taken never to end.
const FUEL_CEILING: u64 = 50_000_000;

/// Returns a machine about to run `function` of `program` with `args`.
pub fn start(program: &Program, function: &str, args: &[Value]) -> Machine {
    Machine::new(program, function, args).unwrap_or_else(|| {
        panic!(
            "`{function}` is a function of the program taking {} argument(s)",
            args.len()
        )
    })
}

/// Returns a machine about to run `member` of `behavior`, in the state the
/// instance in `host` is in.
pub fn start_member(
    program: &Program,
    behavior: &str,
    member: &str,
    args: &[Value],
    host: &Host,
) -> Machine {
    let function = resolve_member(program, behavior, member, host)
        .unwrap_or_else(|| panic!("`{behavior}` has a member `{member}`"));
    start(program, &function, args)
}

/// Returns the host `function` of `program` runs on by itself: an instance of
/// its behavior when it is a member (`Guard.Attack`), an empty one otherwise.
pub fn host_for(program: &Program, function: &str) -> Host {
    match function.split_once('.') {
        Some((behavior, _)) => instance(program, behavior),
        None => Host::new(),
    }
}

/// Returns what `function` gives on [its own host](host_for); panics when it
/// faults or stops on its way.
pub fn run(program: &Program, function: &str, args: &[Value]) -> Value {
    run_on(&mut host_for(program, function), program, function, args)
}

/// Returns what `function` gives on `host`; panics when it faults or stops
/// on its way.
pub fn run_on(host: &mut Host, program: &Program, function: &str, args: &[Value]) -> Value {
    let mut machine = start(program, function, args);
    let run = machine.run(program, host, FUEL_CEILING);
    assert_eq!(run, Run::Completed, "`{function}` completes");
    machine.result()
}

/// Returns what `function` gives on [its own host](host_for), run to its end
/// through its waits, or the fault it ends in.
pub fn try_run(program: &Program, function: &str, args: &[Value]) -> Result<Value, Fault> {
    let mut host = host_for(program, function);
    finish(&mut start(program, function, args), program, &mut host)
}

/// Returns what `function` gives on [its own host](host_for), run `slice`
/// fuel at a time, and all the fuel it spent.
pub fn run_sliced(program: &Program, function: &str, args: &[Value], slice: u64) -> (Value, u64) {
    let mut host = host_for(program, function);
    finish_sliced(
        &mut start(program, function, args),
        program,
        &mut host,
        slice,
    )
    .unwrap_or_else(|fault| panic!("`{function}` at a slice of {slice}: {fault:?}"))
}

/// Returns the fuel `function` spends from its start to its end.
pub fn cost_of(program: &Program, function: &str, args: &[Value]) -> u64 {
    run_sliced(program, function, args, u64::MAX).1
}

/// Asserts that each `(function, args, outcome)` of `cases` ends in its
/// outcome, and names every one that does not.
pub fn assert_outcomes(program: &Program, cases: &[(&str, &[Value], Result<Value, Fault>)]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(function, args, wanted)| {
            let got = try_run(program, function, args);
            (got != *wanted)
                .then(|| format!("`{function}({args:?})`: expected {wanted:?}, got {got:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Returns the text `function` gives on a new host.
pub fn run_text(program: &Program, function: &str, args: &[Value]) -> String {
    let mut host = Host::new();
    let mut machine = start(program, function, args);
    let run = machine.run(program, &mut host, FUEL_CEILING);
    assert_eq!(run, Run::Completed, "`{function}` completes");
    shown(&machine, program, &host).unwrap_or_else(|why| panic!("`{function}`: {why}"))
}

/// Returns what `function` gives on `host`, and the commands it queued.
pub fn run_with_commands(
    mut host: Host,
    program: &Program,
    function: &str,
    args: &[Value],
) -> (Value, Vec<WorldCommand>) {
    let value = run_on(&mut host, program, function, args);
    (value, host.commands.as_slice().to_vec())
}

/// Returns the commands `function` queued when run for [`SUBJECT`].
pub fn queued(program: &Program, function: &str, args: &[Value]) -> Vec<WorldCommand> {
    run_with_commands(Host::new().for_entity(SUBJECT), program, function, args).1
}

/// Returns what `member` of the instance in `host` gives, called in a
/// [`next_frame`] and run to its end through its waits.
pub fn call(
    program: &Program,
    behavior: &str,
    member: &str,
    args: &[Value],
    host: &mut Host,
) -> Result<Value, Fault> {
    next_frame(host);
    let mut machine = start_member(program, behavior, member, args, host);
    finish(&mut machine, program, host)
}

/// Runs `machine` to its end, every wait answered by the [`next_frame`].
pub fn finish(machine: &mut Machine, program: &Program, host: &mut Host) -> Result<Value, Fault> {
    finish_sliced(machine, program, host, u64::MAX).map(|(value, _)| value)
}

/// Runs `machine` to its end, `slice` fuel a run and a [`next_frame`]
/// between two runs, and returns its result with all the fuel it spent.
pub fn finish_sliced(
    machine: &mut Machine,
    program: &Program,
    host: &mut Host,
    slice: u64,
) -> Result<(Value, u64), Fault> {
    let mut spent = 0;
    while spent < FUEL_CEILING {
        let (run, cost) = machine.run_counting(program, host, slice.min(FUEL_CEILING));
        spent += cost;
        match run {
            Run::Completed => return Ok((machine.result(), spent)),
            Run::Faulted(fault) => return Err(fault),
            Run::Suspended(why) => assert!(
                cost > 0 || why == Suspension::Awaiting,
                "no progress at a slice of {slice}"
            ),
        }
        next_frame(host);
    }
    panic!("still running after {FUEL_CEILING} fuel");
}

/// Runs `machine` as [`finish_sliced`] does, and returns its result
/// [`shown`], or the fault it ended in.
pub fn finish_shown(
    machine: &mut Machine,
    program: &Program,
    host: &mut Host,
    slice: u64,
) -> Result<String, String> {
    finish_sliced(machine, program, host, slice).map_err(|fault| format!("{fault:?}"))?;
    shown(machine, program, host)
}

/// Returns the text or the number `machine` returned, or why it cannot be read.
pub fn shown(machine: &Machine, program: &Program, host: &Host) -> Result<String, String> {
    match machine.result() {
        Value::Int(n) => Ok(n.to_string()),
        text => machine
            .resolve_str(text, program, host)
            .map(str::to_owned)
            .map_err(|fault| format!("{fault:?}")),
    }
}

/// Returns `function` of `program`, stopped in `host` at its first `await`.
pub fn stopped(program: &Program, function: &str, args: &[Value], host: &mut Host) -> Machine {
    let mut machine = start(program, function, args);
    assert_eq!(
        machine.run(program, host, FUEL_CEILING),
        Run::Suspended(Suspension::Awaiting),
        "`{function}` stops at its await"
    );
    machine
}

/// Takes `host` to its next frame, its wait over and its frame memory
/// [`occupied`](occupy) by others.
pub fn next_frame(host: &mut Host) {
    host.awaiting = None;
    host.end_frame();
    occupy(host);
}

/// Allocates arrays and texts in the frame memory of `host`: a reference kept
/// from another frame then names one of them, never what it was taken from.
pub fn occupy(host: &mut Host) {
    for n in 0..4 {
        for object in [
            Object::Array(vec![Value::Int(-7); n + 2]),
            Object::Str(format!("other {n}")),
        ] {
            host.arena.alloc(object).expect("the arena has room");
        }
    }
}

/// Returns a host whose frame memory is already [`occupied`](occupy).
pub fn occupied_host() -> Host {
    let mut host = Host::new();
    occupy(&mut host);
    host
}
