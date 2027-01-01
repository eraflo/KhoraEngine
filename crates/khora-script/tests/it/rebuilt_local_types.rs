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

//! A rebuilt frame carries a local's value exactly when the local can hold it.
//!
//! An edit after an `await` rebuilds the frame at the same site, each local
//! carried by name and type; the statements before the `await` do not run
//! again. A value the new local cannot hold must not be carried — and a value
//! it *can* hold must not force a restart, which runs those statements twice.

use crate::support::{build, int_fields, resumed};
use khora_script::vm::ResumeTier;
use khora_script::Program;

/// `Guard` with `attack` as its member `Attack`.
fn guard(attack: &str) -> Program {
    build(&format!(
        "behavior Guard {{
             int starts = 0;
             int landed = 0;
             int extra = 0;
             {attack}
         }}"
    ))
}

/// Runs `Attack` of `original` to its `await`, freezes it, and resumes it into
/// `edited` on the same instance: the tier, and `(starts, landed, extra)` once
/// it finished.
fn attack_resumed(original: &str, edited: &str) -> (ResumeTier, [Option<i64>; 3]) {
    let edited = guard(edited);
    let attack = resumed(&guard(original), &edited, "Guard.Attack", &[]);
    let names = ["starts", "landed", "extra"];
    let fields = int_fields(&edited, "Guard", names, &attack.host);
    (attack.tier, fields)
}

/// `var b = maybe` holds the `null` of an `int?` — a value it can hold. An
/// edit after the `await` that leaves `b` as it was rebuilds the frame; the
/// `starts += 1` before the `await` runs once.
///
/// Observed: the site records `b` as `int` and the rebuild guard refuses its
/// `null`, so the body restarts — `Restarted`, `starts == 2`.
#[test]
fn a_var_holding_null_is_carried_into_the_same_var() {
    let (tier, fields) = attack_resumed(
        "async void Attack() {
             starts += 1;
             int? maybe = null;
             var b = maybe;
             await 1.0s;
             landed = b ?? 41;
         }",
        "async void Attack() {
             starts += 1;
             int? maybe = null;
             var b = maybe;
             await 1.0s;
             extra += 1;
             landed = b ?? 41;
         }",
    );

    assert_eq!(tier, ResumeTier::Rebuilt, "{fields:?}");
    assert_eq!(
        fields,
        [Some(1), Some(41), Some(1)],
        "(starts, landed, extra)"
    );
}

/// `int count;` declared without a value and not yet assigned at the `await`
/// is an unassigned `int`. An edit after the `await` rebuilds the frame; the
/// statements before it run once.
///
/// Observed: the local holds `Unit`, the rebuild guard refuses it as an
/// `int`, and the body restarts — `Restarted`, `starts == 2`.
#[test]
fn a_local_declared_without_a_value_does_not_force_a_restart() {
    let (tier, fields) = attack_resumed(
        "async void Attack() {
             starts += 1;
             int count;
             await 1.0s;
             count = 3;
             landed = count;
         }",
        "async void Attack() {
             starts += 1;
             int count;
             await 1.0s;
             extra += 1;
             count = 3;
             landed = count;
         }",
    );

    assert_eq!(tier, ResumeTier::Rebuilt, "{fields:?}");
    assert_eq!(
        fields,
        [Some(1), Some(3), Some(1)],
        "(starts, landed, extra)"
    );
}

/// `var hit = this` is an `Entity`; edited to `var hit = true` it is a `bool`.
/// Both are recorded as `var`, which the rebuild guard takes on trust, so the
/// entity must not reach the `bool` local: the body restarts, or at least
/// never hands an entity to `if`.
///
/// Observed: `Rebuilt`, then `if (hit)` faults with `TypeMismatch { expected:
/// "bool", found: "Entity" }`.
#[test]
fn a_var_whose_type_changed_is_not_carried() {
    let (tier, fields) = attack_resumed(
        "async void Attack() {
             starts += 1;
             var hit = this;
             await 1.0s;
             landed = 1;
         }",
        "async void Attack() {
             starts += 1;
             var hit = true;
             await 1.0s;
             if (hit) { landed = 2; }
         }",
    );

    assert_eq!(fields[1], Some(2), "landed, resumed {tier:?}");
}
