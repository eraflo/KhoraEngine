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

//! A frame standing in a `null` or `_` arm of a `match` whose subject is
//! computed — a field read, a call — survives an edit of the other arms.
//!
//! The subject is evaluated into a temporary. An arm that binds nothing may
//! leave it live while its body runs, so where that arm sits must not decide
//! what an await in it records: the arm's name does not depend on its
//! position, and neither may what a rebuilt frame needs from it.

use crate::support::{build, int_fields, resumed};
use khora_script::vm::ResumeTier;
use khora_script::Program;

/// `Guard` with `Attack()` matching its field `best` — never set, so `null` —
/// with `arms`.
fn guard(arms: &str) -> Program {
    build(&format!(
        "behavior Guard {{
             int starts = 0;
             int landed = 0;
             int? best;
             async void Attack() {{
                 starts += 1;
                 match (best) {{
                     {arms}
                 }}
             }}
         }}"
    ))
}

/// `Guard.Attack()` of `original` stopped at its await, resumed into `edited`:
/// the tier and `(starts, landed)` once it finished.
fn attack_resumed(original: &Program, edited: &Program) -> (ResumeTier, [Option<i64>; 2]) {
    let attack = resumed(original, edited, "Guard.Attack", &[]);
    let site = &attack.frozen.frames.last().expect("a frame").site;
    assert!(
        site.contains("/arm"),
        "the premise: frozen in an arm, `{site}`"
    );
    let fields = int_fields(edited, "Guard", ["starts", "landed"], &attack.host);
    (attack.tier, fields)
}

const NULL_ARM: &str = "null => { await 1.0s; landed = -1; }";

/// **The arms reordered, the suspended one moving down.** The body stopped in
/// the first arm, `null`, over the field read `best`; the edit moves `int t`
/// above it. The `null` arm says what it said, its site keeps its name, and
/// the frame is rebuilt there — `starts += 1` is not run a second time.
#[test]
fn a_frame_in_a_null_arm_over_a_computed_subject_rebuilds_after_the_arms_are_reordered() {
    let original = guard(&format!("{NULL_ARM} int t => {{ landed = t; }}"));
    let edited = guard(&format!("int t => {{ landed = t; }} {NULL_ARM}"));

    assert_eq!(
        attack_resumed(&original, &edited),
        (ResumeTier::Rebuilt, [Some(1), Some(-1)]),
        "(tier, [starts, landed])"
    );
}
