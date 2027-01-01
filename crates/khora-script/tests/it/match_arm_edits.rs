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

//! A frame standing inside a `match` arm survives an edit of the *other*
//! arms' patterns.
//!
//! An arm is named by what it matches, not by where it sits, so that an arm
//! added, removed, reordered or re-patterned leaves the sites of the others
//! alone: a body suspended in the `int t` arm is rebuilt there after its
//! sibling arms moved or changed.

use crate::support::{build, int_fields, resumed};
use khora_script::vm::ResumeTier;
use khora_script::{Program, Value};

/// `Guard` with `Attack(int? target)` matching `target` with `arms`.
fn guard(arms: &str) -> Program {
    build(&format!(
        "behavior Guard {{
             int starts = 0;
             int landed = 0;
             async void Attack(int? target) {{
                 starts += 1;
                 match (target) {{
                     {arms}
                 }}
             }}
         }}"
    ))
}

/// `Guard.Attack(5)` of `original` stopped at its await, resumed into
/// `edited`: the tier and `(starts, landed)` once it finished.
fn attack_resumed(original: &Program, edited: &Program) -> (ResumeTier, [Option<i64>; 2]) {
    let attack = resumed(original, edited, "Guard.Attack", &[Value::Int(5)]);
    let site = &attack.frozen.frames.last().expect("a frame").site;
    assert!(
        site.contains("/arm"),
        "the premise: frozen in an arm, `{site}`"
    );
    let fields = int_fields(edited, "Guard", ["starts", "landed"], &attack.host);
    (attack.tier, fields)
}

const PRESENT_ARM: &str = "int t => { await 1.0s; landed = t; }";

/// **Arms reordered.** The `null` arm moves above the `int t` arm the body is
/// suspended in; that arm says the same thing, so its site is the same and
/// the frame is rebuilt there — the statement before the `match` is not run
/// again.
#[test]
fn a_frame_inside_a_match_arm_rebuilds_after_the_arms_are_reordered() {
    let original = guard(&format!("{PRESENT_ARM} null => {{ landed = -1; }}"));
    let edited = guard(&format!("null => {{ landed = -1; }} {PRESENT_ARM}"));

    assert_eq!(
        attack_resumed(&original, &edited),
        (ResumeTier::Rebuilt, [Some(1), Some(5)]),
        "(tier, [starts, landed])"
    );
}

/// **Another arm's pattern edited.** `_` becomes `null` — the same cases
/// covered, the suspended arm untouched — and the frame is rebuilt in it.
#[test]
fn a_frame_inside_a_match_arm_rebuilds_after_another_arms_pattern_changes() {
    let original = guard(&format!("{PRESENT_ARM} _ => {{ landed = -1; }}"));
    let edited = guard(&format!("{PRESENT_ARM} null => {{ landed = -1; }}"));

    assert_eq!(
        attack_resumed(&original, &edited),
        (ResumeTier::Rebuilt, [Some(1), Some(5)]),
        "(tier, [starts, landed])"
    );
}
