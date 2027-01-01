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

//! A sweep cut part-way and taken back by edited code.
//!
//! A hot reload that edits code outside a query rebuilds a frame stopped
//! anywhere in its sweep — a nested one included — at the same sites: the
//! rows it took, the row it stood on and its bindings come back, and the
//! sweep finishes visiting each row once. A nested sweep handed fuel slice by
//! slice does the same within the overdraft bound. A function's fingerprint
//! names its queries by the components they match, never by where the
//! program lists them.

use crate::support::{build_with_engine, crowd, fresh_store, int_field, seeing, start, SUBJECT};

use khora_core::script::PendingBody;
use khora_script::arena::PersistentStore;
use khora_script::vm::{resume, Program, ResumeTier, Run, Suspension, Value};
use khora_script::Host;

const ENGINE: &str = "
component Health { int current; int max; }
component Regen { float rate; }
component Dead { float since; }
";

/// The rows of `without Dead`, folded `total * 10 + current`.
const VISITED: i64 = 123_567;

/// Returns a host for the census with `fields`, in the crowd.
fn host_over(fields: PersistentStore) -> Host {
    let host = Host::new().with_fields(fields).for_entity(SUBJECT);
    seeing(host, crowd())
}

/// `Census.Update` with `sweep` as its query, and `after` once it is done.
fn census(sweep: &str, after: &str) -> Program {
    build_with_engine(
        ENGINE,
        &format!(
            "behavior Census {{
             int total = 0;
             void Update(float dt) {{
                 total = 0;
                 {sweep}
                 {after}
             }}
         }}"
        ),
    )
}

const FLAT: &str = "foreach (Entity e, Health h, Regen r) without Dead {
    int seen = h.current;
    total = total * 10 + seen;
}";

/// Each outer row finds itself once among the inner rows.
const NESTED: &str = "foreach (Entity e, Health h) without Dead {
    int seen = h.current;
    foreach (Health k, Regen r) {
        if (k.current == seen) { total = total * 10 + seen; }
    }
}";

/// **A sweep cut anywhere is rebuilt into an edit after it.** Stopped for
/// fuel at every point of `Update`, frozen, and resumed into the same body
/// with a statement added after the query, the frame is rebuilt — never
/// restarted — and finishes the sweep it was in: every row once, in order.
#[test]
fn a_sweep_frozen_part_way_is_rebuilt_into_an_edited_body() {
    for (label, sweep) in [("flat", FLAT), ("nested", NESTED)] {
        let original = census(sweep, "");
        let edited = census(sweep, "total = total + 0;");

        let mut stops = 0;
        for fuel in 1..=400 {
            let mut host = host_over(fresh_store(&original, "Census"));
            let mut machine = start(&original, "Census.Update", &[Value::Float(0.1)]);
            match machine.run(&original, &mut host, fuel) {
                Run::Completed => break,
                Run::Suspended(Suspension::OutOfFuel) => {}
                other => panic!("{label}, fuel {fuel}: {other:?}"),
            }
            stops += 1;
            host.end_frame();
            let frozen = machine
                .freeze(&original, PendingBody::Update)
                .unwrap_or_else(|| panic!("{label}: a sweep stopped at fuel {fuel} freezes"));

            let (mut thawed, tier) = resume(&frozen, original.fingerprint(), &edited)
                .unwrap_or_else(|abandoned| panic!("{label}, fuel {fuel}: {abandoned:?}"));
            assert_eq!(
                tier,
                ResumeTier::Rebuilt,
                "{label}: a frame stopped at fuel {fuel} is rebuilt at its site"
            );
            let mut next = host_over(host.fields.clone());
            assert_eq!(
                thawed.run(&edited, &mut next, u64::MAX),
                Run::Completed,
                "{label}, fuel {fuel}"
            );
            assert_eq!(
                int_field(&edited, "Census", "total", &next),
                Some(VISITED),
                "{label}: every row once, in order, rebuilt after fuel {fuel}"
            );
        }
        assert!(stops > 20, "{label}: the sweep stopped only {stops} times");
    }
}

/// **A nested sweep short of fuel resumes where it stopped**, slice after
/// slice, every run within the program's overdraft bound.
#[test]
fn a_nested_sweep_short_of_fuel_visits_each_pair_once() {
    let program = census(NESTED, "");
    for slice in 1..=20 {
        let mut host = host_over(fresh_store(&program, "Census"));
        let mut machine = start(&program, "Census.Update", &[Value::Float(0.1)]);
        let mut runs = 0;
        loop {
            runs += 1;
            assert!(runs < 100_000, "no end at slice {slice}");
            let (outcome, spent) = machine.run_counting(&program, &mut host, slice);
            assert!(
                spent <= slice + program.max_overdraft(),
                "slice {slice}: spent {spent}, bound {}",
                program.max_overdraft()
            );
            match outcome {
                Run::Completed => break,
                Run::Suspended(Suspension::OutOfFuel) => {
                    host.end_frame();
                }
                other => panic!("slice {slice}: {other:?}"),
            }
        }
        assert_eq!(
            int_field(&program, "Census", "total", &host),
            Some(VISITED),
            "every outer row once, at slice {slice}"
        );
    }
}

/// **A query is fingerprinted by what it matches.** Another function's query
/// listed before it leaves a function's fingerprint alone; a different
/// `without`, `with` or bound component changes it.
#[test]
fn a_function_fingerprint_names_its_queries_not_their_index() {
    let update = |program: &Program| {
        program
            .function("Census.Update")
            .expect("`Update` is a function")
            .fingerprint
    };
    let behavior = |header: &str| {
        format!(
            "behavior Census {{
                 int total = 0;
                 void Update(float dt) {{ {header} {{ total += 1; }} }}
             }}"
        )
    };
    let base = build_with_engine(ENGINE, &behavior("foreach (Health h) without Dead"));

    let shifted = build_with_engine(
        ENGINE,
        &format!(
            "fn int Count() {{ int n = 0; foreach (Regen r) {{ n += 1; }} return n; }}\n{}",
            behavior("foreach (Health h) without Dead")
        ),
    );
    assert_eq!(
        update(&base),
        update(&shifted),
        "a query listed before this one changes nothing here"
    );

    for header in [
        "foreach (Health h) without Regen",
        "foreach (Health h) with Dead",
        "foreach (Regen h) without Dead",
        "foreach (Health h) with Regen without Dead",
    ] {
        assert_ne!(
            update(&base),
            update(&build_with_engine(ENGINE, &behavior(header))),
            "`{header}` matches other rows"
        );
    }
}
