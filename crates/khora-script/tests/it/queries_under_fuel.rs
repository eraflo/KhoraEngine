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

//! A sweep short of fuel stops where it is and resumes there.
//!
//! A query's body is a body like any other: out of fuel, it stops at its next
//! safepoint — mid-row or between rows — and the next run carries on from
//! that very point, so no row is skipped and none is visited twice. A machine
//! frozen there (a save, a hot reload) is thawed onto the same row.

use crate::support::{build_with_engine, crowd, instance, int_field, seeing, start};

use khora_core::script::PendingBody;
use khora_script::vm::{resume, Run, Suspension, Value};

const ENGINE: &str = "
component Health { int current; int max; }
component Regen { float rate; }
component Dead { float since; }
";

/// `Census`: `Update` folds `total * 10 + h.current` over its sweep, so
/// `total` spells the rows visited, in order, each as often as it was.
const CENSUS: &str = "behavior Census {
    int total = 0;
    void Update(float dt) {
        total = 0;
        foreach (Entity e, Health h, Regen r) without Dead {
            int seen = h.current;
            total = total * 10 + seen;
        }
    }
}";

const VISITED: i64 = 123_567;

/// **A sweep resumed run after run visits each row once.** Handed `slice`
/// fuel per run, a frame ending between runs, `Update` stops many times — in
/// the middle of rows and between them — and ends with every row visited
/// once, in entity order: the same total as a whole run.
#[test]
fn a_query_short_of_fuel_resumes_at_the_row_it_stopped_on() {
    let program = build_with_engine(ENGINE, CENSUS);

    let mut whole = seeing(instance(&program, "Census"), crowd());
    let mut machine = start(&program, "Census.Update", &[Value::Float(0.1)]);
    assert_eq!(machine.run(&program, &mut whole, u64::MAX), Run::Completed);
    assert_eq!(
        int_field(&program, "Census", "total", &whole),
        Some(VISITED),
        "the whole run"
    );

    for slice in 1..=12 {
        let mut host = seeing(instance(&program, "Census"), crowd());
        let mut machine = start(&program, "Census.Update", &[Value::Float(0.1)]);
        let mut runs = 0;
        loop {
            runs += 1;
            assert!(runs < 10_000, "no end at slice {slice}");
            match machine.run(&program, &mut host, slice) {
                Run::Completed => break,
                Run::Suspended(Suspension::OutOfFuel) => {
                    host.end_frame();
                }
                other => panic!("slice {slice}: {other:?}"),
            }
        }
        assert!(runs > 6, "slice {slice} stopped only {runs} times");
        assert_eq!(
            int_field(&program, "Census", "total", &host),
            Some(VISITED),
            "every row once, in order, at slice {slice}"
        );
    }
}

/// **A sweep frozen part-way is thawed onto its row.** Stopped for fuel at
/// any point of `Update`, frozen as a save or a reload would, resumed into
/// the same program on a new host and run to its end, the machine finishes
/// the sweep it was in: every row once, in order.
#[test]
fn a_query_frozen_part_way_resumes_on_the_same_row() {
    let program = build_with_engine(ENGINE, CENSUS);

    let mut stops = 0;
    for fuel in 1..=200 {
        let mut host = seeing(instance(&program, "Census"), crowd());
        let mut machine = start(&program, "Census.Update", &[Value::Float(0.1)]);
        match machine.run(&program, &mut host, fuel) {
            Run::Completed => break,
            Run::Suspended(Suspension::OutOfFuel) => {}
            other => panic!("fuel {fuel}: {other:?}"),
        }
        stops += 1;
        host.end_frame();
        let frozen = machine
            .freeze(&program, PendingBody::Update)
            .unwrap_or_else(|| panic!("a sweep stopped at fuel {fuel} freezes"));

        let (mut thawed, _) = resume(&frozen, program.fingerprint(), &program)
            .unwrap_or_else(|abandoned| panic!("fuel {fuel}: abandoned {abandoned:?}"));
        let census = instance(&program, "Census").with_fields(host.fields.clone());
        let mut next = seeing(census, crowd());
        assert_eq!(
            thawed.run(&program, &mut next, u64::MAX),
            Run::Completed,
            "fuel {fuel}"
        );
        assert_eq!(
            int_field(&program, "Census", "total", &next),
            Some(VISITED),
            "every row once, in order, thawed after fuel {fuel}"
        );
    }
    assert!(stops > 6, "the sweep stopped only {stops} times");
}
