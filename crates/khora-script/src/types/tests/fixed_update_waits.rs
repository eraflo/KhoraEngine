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

//! The wait `FixedUpdate` is refused for: the `async` member it reaches first,
//! level by level, each member's calls in the order written.

use super::check_errors;

/// How often each script is checked, for an answer that depends on chance.
const TIMES: usize = 20;

/// Asserts the only mistake of `source`, checked again and again, is that its
/// `FixedUpdate` waits through each of `members` in turn.
fn always_waits_through(source: &str, members: &[&str]) {
    let expected: Vec<String> = members
        .iter()
        .map(|member| format!("`FixedUpdate` may not wait: it calls `{member}`, which is `async`"))
        .collect();
    for _ in 0..TIMES {
        assert_eq!(check_errors(source), expected);
    }
}

#[test]
fn the_wait_named_is_the_first_called_not_the_first_declared() {
    let members = "async void Aim() { await 1s; }
                   async void Beg() { await 1s; }
                   async void Cry() { await 1s; }
                   async void Dig() { await 1s; }";
    for (calls, first) in [
        ("Cry(); Aim(); Dig(); Beg();", "Cry"),
        ("Beg(); Dig(); Cry(); Aim(); Cry();", "Beg"),
        ("if (dt > 1.0) { Dig(); } else { Aim(); } Cry();", "Dig"),
    ] {
        always_waits_through(
            &format!("behavior A {{ {members} void FixedUpdate(float dt) {{ {calls} }} }}"),
            &[first],
        );
    }
}

/// `Aim` is called by `FixedUpdate` itself, `Dig` by what it calls before.
#[test]
fn a_wait_called_directly_comes_before_one_reached_through_an_earlier_call() {
    always_waits_through(
        "behavior A {
             void Step() { Dig(); }
             async void Dig() { await 1s; }
             async void Aim() { await 1s; }
             void FixedUpdate(float dt) { Step(); Aim(); }
         }",
        &["Aim"],
    );
}

#[test]
fn of_two_waits_as_deep_the_one_behind_the_earlier_call_is_named() {
    always_waits_through(
        "behavior A {
             void Look() { Aim(); }
             void Step() { Dig(); }
             async void Aim() { await 1s; }
             async void Dig() { await 1s; }
             void FixedUpdate(float dt) { Step(); Look(); }
         }",
        &["Dig"],
    );
}

/// One mistake per behavior: the first `FixedUpdate` declared that waits, one
/// that does not being passed over.
#[test]
fn one_fixed_update_is_refused_per_behavior() {
    always_waits_through(
        "behavior A {
             async void Hold() { await 1s; }
             state Idle { void FixedUpdate(float dt) { } }
             state Run {
                 async void Dig() { await 1s; }
                 void FixedUpdate(float dt) { Dig(); }
             }
             state Rest { void FixedUpdate(float dt) { Hold(); } }
         }
         behavior B {
             async void Aim() { await 1s; }
             void FixedUpdate(float dt) { Aim(); }
         }",
        &["Dig", "Aim"],
    );
}
