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

//! Which rows a sweep reaches, and how a body leaves it.
//!
//! The rows are taken when the sweep starts and each is checked again when it
//! is reached: a row an earlier row's body took out of the query — a bound
//! component removed, a `without` added — is skipped. `break`, `continue` and
//! `return` leave a query as they leave any loop, the innermost one first. A
//! query run again — inside another loop — takes its rows again.

use crate::support::{build_with_engine, crowd, instance, run_on, seeing};

use khora_script::vm::{Program, Value};

const ENGINE: &str = "
component Health { int current; int max; }
component Regen { float rate; }
component Dead { float since; }
";

/// Runs `Census.<function>` whole on a fresh instance, returning its result.
fn run(program: &Program, function: &str) -> Value {
    let mut host = seeing(instance(program, "Census"), crowd());
    run_on(&mut host, program, &format!("Census.{function}"), &[])
}

/// **A row an earlier row's body took out of the query is skipped.** At the
/// first row, the body removes `Health` from entity 50 and gives entity 60
/// `Dead`: both were taken as rows, neither still matches when reached — and
/// the rows around them are visited as before.
#[test]
fn a_row_an_earlier_row_took_out_of_the_query_is_skipped() {
    let program = build_with_engine(
        ENGINE,
        "behavior Census {
             int Sweep() {
                 int total = 0;
                 foreach (Entity e, Health h) without Dead {
                     if (h.current == 1) {
                         foreach (Entity f, Health k) {
                             if (k.current == 5) { f.Remove(Health); }
                             if (k.current == 6) { f.Add(Dead { since: 0.0 }); }
                         }
                     }
                     total = total * 10 + h.current;
                 }
                 return total;
             }
         }",
    );

    assert_eq!(run(&program, "Sweep"), Value::Int(1237));
}

/// **`break`, `continue` and `return` leave a query as they leave a loop**:
/// `continue` goes on to the next row, `break` ends the sweep, and inside a
/// nested query both are the inner sweep's — `return` leaves every sweep.
#[test]
fn break_continue_and_return_leave_a_query_as_they_leave_a_loop() {
    let program = build_with_engine(
        ENGINE,
        "behavior Census {
             int Flat() {
                 int total = 0;
                 foreach (Entity e, Health h) {
                     if (h.current == 2) { continue; }
                     if (h.current == 5) { break; }
                     total = total * 10 + h.current;
                 }
                 return total;
             }
             int Inner() {
                 int total = 0;
                 foreach (Health h) {
                     foreach (Health k) {
                         if (k.current == 3) { break; }
                         if (k.current == 1) { continue; }
                         total += 1;
                     }
                     total = total * 10;
                 }
                 return total;
             }
             int Out() {
                 foreach (Health h) without Dead {
                     foreach (Health k, Regen r) {
                         if (h.current == 2 && k.current == 3) {
                             return h.current * 10 + k.current;
                         }
                     }
                 }
                 return -1;
             }
         }",
    );

    assert_eq!(
        run(&program, "Flat"),
        Value::Int(134),
        "1, 3, 4, then 5 breaks"
    );
    // Each outer row: the inner sweep skips 1, counts 2, stops at 3.
    assert_eq!(run(&program, "Inner"), Value::Int(11_111_110));
    assert_eq!(run(&program, "Out"), Value::Int(23));
}

/// **A query run again takes its rows again.** Inside a `while`, the second
/// and third sweeps see the `Dead` the first one added to entity 10.
#[test]
fn a_query_in_a_loop_takes_its_rows_again_each_time() {
    let program = build_with_engine(
        ENGINE,
        "behavior Census {
             int Sweeps() {
                 int total = 0;
                 int pass = 0;
                 while (pass < 3) {
                     int seen = 0;
                     foreach (Entity e, Health h) without Dead {
                         seen += 1;
                         if (pass == 0 && h.current == 1) { e.Add(Dead { since: 1.0 }); }
                     }
                     total = total * 10 + seen;
                     pass += 1;
                 }
                 return total;
             }
         }",
    );

    assert_eq!(run(&program, "Sweeps"), Value::Int(655));
}
