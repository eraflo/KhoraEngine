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

//! A name bound by `if (var …)`, `while (var …)` or a `match` arm, and a local
//! of the branch that shadows it, never take each other's value when a frame
//! is rebuilt.
//!
//! The checker lets the branch redeclare the bound name — the binding is a
//! scope of its own, the branch's block another. When an edit removes the
//! shadowing local, the frame suspended after it must come back with the
//! bound value where the edited code reads it, not the removed shadow's.

use crate::support::{build, int_field, resumed};
use khora_script::{Program, Value};

/// `Guard` with `Attack(int? a)` holding `body`.
fn guard(body: &str) -> Program {
    build(&format!(
        "behavior Guard {{
             int landed = 0;
             int left = 1;
             int? Next() {{
                 if (left == 0) {{ return null; }}
                 left -= 1;
                 return 5;
             }}
             async void Attack(int? a) {{
                 {body}
             }}
         }}"
    ))
}

/// `Guard.Attack(5)` of `original` stopped at its await, resumed into `edited`
/// and run to its end: `landed` afterwards, whichever tier took it back.
fn landed_after_resume(original: &Program, edited: &Program) -> Option<i64> {
    let attack = resumed(original, edited, "Guard.Attack", &[Value::Int(5)]);
    int_field(edited, "Guard", "landed", &attack.host)
}

/// **`if (var x = a)`.** The then-branch shadowed `x` with `x * 10` before
/// its await; the edit removes the shadow. The edited code reads the bound
/// `x`, 5 — not the removed shadow's 50.
#[test]
fn an_if_var_name_does_not_take_the_value_of_a_removed_shadow() {
    let original = guard(
        "if (var x = a) {
             int x = x * 10;
             await 1.0s;
             landed = x;
         }",
    );
    let edited = guard(
        "if (var x = a) {
             await 1.0s;
             landed = x;
         }",
    );

    assert_eq!(landed_after_resume(&original, &edited), Some(5));
}

/// **A `match` arm.** The same edit inside an `int t` arm.
#[test]
fn a_match_arm_name_does_not_take_the_value_of_a_removed_shadow() {
    let original = guard(
        "match (a) {
             int t => {
                 int t = t * 10;
                 await 1.0s;
                 landed = t;
             }
             null => { landed = -1; }
         }",
    );
    let edited = guard(
        "match (a) {
             int t => {
                 await 1.0s;
                 landed = t;
             }
             null => { landed = -1; }
         }",
    );

    assert_eq!(landed_after_resume(&original, &edited), Some(5));
}

/// **`while (var t = Next())`.** The same edit in the loop's body.
#[test]
fn a_while_var_name_does_not_take_the_value_of_a_removed_shadow() {
    let original = guard(
        "while (var t = Next()) {
             int t = t * 10;
             await 1.0s;
             landed = t;
         }",
    );
    let edited = guard(
        "while (var t = Next()) {
             await 1.0s;
             landed = t;
         }",
    );

    assert_eq!(landed_after_resume(&original, &edited), Some(5));
}
