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

//! Freezing a stopped body and carrying it on, in its program or in an edit.

use khora_core::script::{FrozenMachine, PendingBody};
use khora_script::vm::{resume, ResumeTier};
use khora_script::{Host, Machine, Program, Run, Suspension, Value};

use super::{cost_of, finish, host_for, start, stopped};

/// A body stopped at its first `await` in one program and finished in an edit
/// of it.
pub struct Resumed {
    /// The body as it was frozen at its `await`.
    pub frozen: FrozenMachine,
    /// How the edit took it up.
    pub tier: ResumeTier,
    /// The host it finished on, with the instance's fields.
    pub host: Host,
}

/// Returns `function` stopped at its first `await` in `original`, then
/// finished in `edited` on a new host that kept the instance's fields; panics
/// when the edit abandons it or it faults there.
pub fn resumed(original: &Program, edited: &Program, function: &str, args: &[Value]) -> Resumed {
    let mut before = host_for(original, function);
    let machine = stopped(original, function, args, &mut before);
    let frozen = frozen(&machine, original, PendingBody::Sequence);
    let (mut machine, tier) = thawed(&frozen, original, edited);
    let mut host = host_for(edited, function).with_fields(before.fields);
    finish(&mut machine, edited, &mut host)
        .unwrap_or_else(|fault| panic!("faulted once resumed {tier:?}: {fault:?}"));
    Resumed { frozen, tier, host }
}

/// Returns `machine` of `program` as a save keeps it.
pub fn frozen(machine: &Machine, program: &Program, body: PendingBody) -> FrozenMachine {
    machine
        .freeze(program, body)
        .expect("a machine of its program freezes")
}

/// Returns the machine `frozen` in `original` gives in `edited`, and how.
fn thawed(frozen: &FrozenMachine, original: &Program, edited: &Program) -> (Machine, ResumeTier) {
    resume(frozen, original.fingerprint(), edited)
        .unwrap_or_else(|abandoned| panic!("abandoned: {abandoned:?}"))
}

/// Returns `F` of `program` frozen wherever it runs out of fuel, at every
/// slice up to its whole cost, each with its slice.
pub fn every_cut(program: &Program) -> Vec<(u64, FrozenMachine)> {
    let mut cuts = Vec::new();
    for slice in 1..=cost_of(program, "F", &[]) {
        let mut machine = start(program, "F", &[]);
        let mut host = Host::new();
        loop {
            match machine.run(program, &mut host, slice) {
                Run::Completed => break,
                Run::Suspended(Suspension::OutOfFuel) => {
                    cuts.push((slice, frozen(&machine, program, PendingBody::Update)));
                }
                other => panic!("slice {slice}: {other:?}"),
            }
        }
    }
    cuts
}

/// Asserts that `function` gives `expected` at every slice of fuel up to its
/// whole cost, when each stop for fuel freezes it and resumes the copy.
pub fn assert_survives_every_cut(
    program: &Program,
    function: &str,
    args: &[Value],
    expected: &Value,
) {
    for slice in 1..=cost_of(program, function, args).max(60) {
        let mut host = host_for(program, function);
        let mut machine = start(program, function, args);
        let mut cuts = 0;
        loop {
            match machine.run(program, &mut host, slice) {
                Run::Completed => break,
                Run::Suspended(Suspension::Awaiting) => host.awaiting = None,
                Run::Suspended(Suspension::OutOfFuel) => {
                    cuts += 1;
                    assert!(cuts < 100_000, "slice {slice}: no progress");
                    let frozen = frozen(&machine, program, PendingBody::Update);
                    let (copy, tier) = thawed(&frozen, program, program);
                    assert_eq!(tier, ResumeTier::Exact, "slice {slice}, cut {cuts}");
                    machine = copy;
                }
                Run::Faulted(fault) => panic!("slice {slice}, cut {cuts}: faulted {fault:?}"),
            }
        }
        assert_eq!(
            &machine.result(),
            expected,
            "`{function}` at a slice of {slice}"
        );
    }
}
