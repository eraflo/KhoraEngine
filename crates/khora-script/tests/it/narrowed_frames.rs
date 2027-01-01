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

//! Frames standing where a `match` or an `if (var …)` chain keeps values
//! nobody named: nested matches cut at every slice, a `null` arm whose
//! subject temporary is still live at its await, and the second branch of an
//! `else if (var …)` chain, each rebuilt or resumed with the right values.

use crate::support::{assert_survives_every_cut, build, int_fields, resumed, run};
use khora_script::vm::ResumeTier;
use khora_script::{Program, Value};

/// **Nested matches share registers safely.** Each arm declares locals over
/// the registers its subject was tested in, and holds an inner `match`; all
/// four cases give their own result, through every cut.
#[test]
fn nested_matches_take_each_case_through_every_cut() {
    let program = build(
        "fn int F(int? a, int? b) {
             int r = 0;
             match (a) {
                 int x => {
                     int keep = x + 1;
                     match (b) {
                         int y => { int z = y * 2; r = keep * 100 + z; }
                         null => { r = keep; }
                     }
                 }
                 null => {
                     int w = 7;
                     match (b) {
                         int y => { r = y + w; }
                         _ => { r = -1 - w; }
                     }
                 }
             }
             return r;
         }",
    );
    let cases = [
        (Value::Int(3), Value::Int(5), 410),
        (Value::Int(3), Value::Null, 4),
        (Value::Null, Value::Int(5), 12),
        (Value::Null, Value::Null, -8),
    ];
    for (a, b, expected) in cases {
        let args = [a, b];
        assert_eq!(run(&program, "F", &args), Value::Int(expected), "{args:?}");
        assert_survives_every_cut(&program, "F", &args, &Value::Int(expected));
    }
}

// ─── Rebuilt after an edit elsewhere ────────────────────────────────────────

fn guard(members: &str) -> Program {
    build(&format!(
        "behavior Guard {{
             int starts = 0;
             int landed = 0;
             int left = 1;
             int? Next() {{
                 if (left == 0) {{ return null; }}
                 left -= 1;
                 return 40 + left;
             }}
             {members}
         }}"
    ))
}

/// `Guard.Attack(args)` of `original` stopped at its await, resumed into
/// `edited`: the tier and `(starts, landed)` once it finished.
fn attack_resumed(
    original: &Program,
    edited: &Program,
    args: &[Value],
) -> (ResumeTier, [Option<i64>; 2]) {
    let attack = resumed(original, edited, "Guard.Attack", args);
    let fields = int_fields(edited, "Guard", ["starts", "landed"], &attack.host);
    (attack.tier, fields)
}

/// **A `null` arm of a called subject.** The subject's temporary is still
/// live at the arm's await; the edit is in the other arm. Rebuilt, the arm
/// finishes and the statements before the `match` are not run again.
#[test]
fn a_frame_in_a_null_arm_of_a_called_subject_rebuilds() {
    let attack = |other: &str| {
        guard(&format!(
            "async void Attack() {{
                 starts += 1;
                 left = 0;
                 match (Next()) {{
                     int t => {{ {other} }}
                     null => {{ await 1.0s; landed = 77; }}
                 }}
             }}"
        ))
    };
    assert_eq!(
        attack_resumed(&attack("landed = 1;"), &attack("landed = 2;"), &[]),
        (ResumeTier::Rebuilt, [Some(1), Some(77)]),
        "(tier, [starts, landed])"
    );
}

/// **The second link of an `else if (var …)` chain.** Each binding's present
/// type is recorded for its own local; the edit is in the first branch. The
/// frame is rebuilt in the second, `y` carried with the value it bound.
#[test]
fn a_frame_in_an_else_if_var_branch_rebuilds() {
    let attack = |first: &str| {
        guard(&format!(
            "async void Attack(int? a, int? b) {{
                 starts += 1;
                 if (var x = a) {{
                     {first}
                 }} else if (var y = b) {{
                     await 1.0s;
                     landed = y;
                 }}
             }}"
        ))
    };
    assert_eq!(
        attack_resumed(
            &attack("landed = x;"),
            &attack("landed = x + 1;"),
            &[Value::Null, Value::Int(6)]
        ),
        (ResumeTier::Rebuilt, [Some(1), Some(6)]),
        "(tier, [starts, landed])"
    );
}
