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

//! A write through a path lands once, in the array the path names when the
//! write happens.
//!
//! `xs[i] = F()` where `F` suspends: the right-hand side runs first, then the
//! path is walked and written — so nothing the write goes through was held
//! across the suspension. A path rooted at a behavior field is the field
//! loaded, written and stored back: loaded *before* the suspension, that store
//! would put back a stale copy and erase whatever another body wrote to the
//! field in the meantime.

use crate::support::{build, call, finish, instance, next_frame, start_member};
use khora_script::vm::{Fault, Program, Run, Suspension, Value};
use khora_script::Host;

/// The guard's `xs`, element by element.
fn elements(program: &Program, host: &mut Host) -> Vec<Result<Value, Fault>> {
    (0..3)
        .map(|i| call(program, "Guard", "At", &[Value::Int(i)], host))
        .collect()
}

const GUARD: &str = r#"behavior Guard {
                           int[] xs = [1, 2, 3];
                           async int Slow() { await 1.0s; return 7; }
                           async void Put() { int i = 1; xs[i] = Slow(); }
                           async void Bump() { xs[1] += Slow(); }
                           void Poke() { xs[0] = 5; }
                           int At(int i) { return xs[i]; }

                           async int Local() {
                               int[] ys = [1, 2, 3];
                               int i = 1;
                               ys[i] = Slow();
                               return ys[0] * 100 + ys[1] * 10 + ys[2];
                           }
                           async int LocalAdd() {
                               int[] ys = [1, 2, 3];
                               ys[1] += Slow();
                               return ys[0] * 100 + ys[1] * 10 + ys[2];
                           }
                           async int Nested() {
                               int[][] grid = [[1, 2], [3]];
                               grid[0][1] = Slow();
                               return grid[0][0] * 100 + grid[0][1] * 10 + grid[1][0];
                           }
                       }"#;

/// **The write lands once, in the array the program reads afterwards.** On a
/// local, a compound write, and a nested path — each with its right-hand side
/// suspended across a frame whose arena was emptied and refilled.
#[test]
fn a_write_through_a_path_lands_once() {
    let program = build(GUARD);
    let cases = [
        ("Local", Value::Int(173)),
        ("LocalAdd", Value::Int(193)),
        ("Nested", Value::Int(173)),
    ];
    let mut wrong = Vec::new();
    for (member, wanted) in cases {
        let mut host = instance(&program, "Guard");
        let mut machine = start_member(&program, "Guard", member, &[], &host);
        assert_eq!(
            machine.run(&program, &mut host, u64::MAX),
            Run::Suspended(Suspension::Awaiting),
            "`{member}`: the premise, stopped inside the right-hand side"
        );
        next_frame(&mut host);
        let got = finish(&mut machine, &program, &mut host);
        if got != Ok(wanted) {
            wrong.push(format!("`{member}`: expected {wanted:?}, got {got:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// **A path rooted at a field is walked when the write happens.** While
/// `xs[1] = Slow()` waits, another body writes `xs[0]`. When the first resumes
/// and writes `xs[1]`, both writes are in the field: the field was not loaded
/// before the wait and stored back stale after it.
#[test]
fn a_field_written_during_the_right_hand_side_keeps_that_write() {
    let program = build(GUARD);
    for (member, second) in [("Put", 7), ("Bump", 9)] {
        let mut host = instance(&program, "Guard");
        let mut machine = start_member(&program, "Guard", member, &[], &host);
        assert_eq!(
            machine.run(&program, &mut host, u64::MAX),
            Run::Suspended(Suspension::Awaiting),
            "`{member}`: the premise, stopped inside the right-hand side"
        );
        next_frame(&mut host);
        call(&program, "Guard", "Poke", &[], &mut host).expect("the other write runs");
        next_frame(&mut host);

        finish(&mut machine, &program, &mut host).expect("the write finishes");
        next_frame(&mut host);
        assert_eq!(
            elements(&program, &mut host),
            [Ok(Value::Int(5)), Ok(Value::Int(second)), Ok(Value::Int(3))],
            "`{member}`: the other body's write survives, and the path's lands"
        );
    }
}

/// Every fuel slice from 1 to 60, the arena emptied between slices: the local
/// writes land exactly as they do run whole.
#[test]
fn a_write_through_a_path_lands_once_at_every_fuel_slice() {
    let program = build(GUARD);
    let mut wrong = Vec::new();
    for (member, wanted) in [
        ("Local", Value::Int(173)),
        ("LocalAdd", Value::Int(193)),
        ("Nested", Value::Int(173)),
    ] {
        for slice in 1..=60u64 {
            let mut host = instance(&program, "Guard");
            let mut machine = start_member(&program, "Guard", member, &[], &host);
            let mut got = Err("never finished".to_owned());
            for _ in 0..100_000 {
                match machine.run(&program, &mut host, slice) {
                    Run::Suspended(_) => next_frame(&mut host),
                    Run::Completed => {
                        got = Ok(machine.result());
                        break;
                    }
                    Run::Faulted(fault) => {
                        got = Err(format!("{fault:?}"));
                        break;
                    }
                }
            }
            if got != Ok(wanted) {
                wrong.push(format!("`{member}` at slice {slice}: {got:?}"));
                break;
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
