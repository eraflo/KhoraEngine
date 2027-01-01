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

//! What a run spends past its fuel is bounded by `Program::max_overdraft`.
//!
//! A run that has used its slice goes on only to the next place it may stop
//! at, and the compiler records the costliest such stretch as the program's
//! overdraft bound — what the DCC relies on to keep a frame. A sized operation
//! the run starts at is the one stated exception (it runs alone in its slice);
//! every other operation, however large, either fits in the bound or is a
//! place the run stops before.

use crate::support::{build, instance, ints, start_member};
use khora_script::vm::Run;

/// **No run spends more than its fuel plus the overdraft bound, unless it
/// started at a sized operation.** A guard holds a ten-by-hundred grid as its
/// field's default, so the code is short and the data is large. `Put`
/// writes one cell through the field (`grid[0][0] = 1`); `Go` enters a state
/// with the grid as its argument. Each body begins with a one-unit statement,
/// so no sized operation is the first thing its first run does. Run once at
/// every fuel from 1 to 3 000, the first run never spends more than
/// `fuel + max_overdraft`. A store or a `become` that is charged its size but
/// never stopped before — and counted as one unit by the bound — breaks this
/// by about a thousand.
#[test]
fn no_run_spends_past_its_fuel_more_than_the_overdraft_bound() {
    let program = build(&format!(
        "behavior Guard {{
             int[][] grid = [{}];
             void Put() {{ int k = 0; grid[0][0] = 1; }}
             state Idle {{
                 void Go() {{ int k = 0; become Wide(grid); }}
             }}
             state Wide(int[][] g) {{ int First() {{ return g.Length; }} }}
         }}",
        vec![format!("[{}]", ints(100)); 10].join(", ")
    ));
    let bound = program.max_overdraft();
    let mut wrong = Vec::new();
    for member in ["Put", "Go"] {
        let mut worst: Option<(u64, u64)> = None;
        for fuel in 1..=3_000u64 {
            let mut host = instance(&program, "Guard");
            let mut machine = start_member(&program, "Guard", member, &[], &host);
            let (run, spent) = machine.run_counting(&program, &mut host, fuel);
            assert!(
                !matches!(run, Run::Faulted(_)),
                "`{member}` faulted at fuel {fuel}: {run:?}"
            );
            let past = spent.saturating_sub(fuel);
            if past > bound && worst.is_none_or(|(_, seen)| past > seen) {
                worst = Some((fuel, past));
            }
        }
        if let Some((fuel, past)) = worst {
            wrong.push(format!(
                "`{member}`: at fuel {fuel} the run spent {past} past its fuel; the bound is {bound}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
