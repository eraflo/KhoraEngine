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

//! Which calls a system may not make: those to a free function that reads the
//! subject, itself or through the free functions it calls.

use crate::diagnostics::Span;
use crate::types::behavior_scope::BehaviorScope;
use crate::types::subject_calls::SubjectCalls;
use crate::types::{FnInfo, Ty};

/// A native that reads the subject.
const NATIVE: &str = crate::native::world::SUBJECT_NATIVES[0];

/// The calls of a module declaring the free functions `names`.
fn declaring(names: &[&str]) -> SubjectCalls {
    let mut calls = SubjectCalls::default();
    for name in names {
        calls.declare(name);
    }
    calls
}

/// Checks the body of `function`, which calls each of `callees`.
fn body(calls: &mut SubjectCalls, function: &str, callees: &[&str]) {
    calls.enter(function);
    for callee in callees {
        calls.note(callee, at(0), &BehaviorScope::default());
    }
    calls.leave();
}

/// The span of a call, told from others by where it starts.
fn at(start: u32) -> Span {
    Span::new(start, start + 1)
}

/// The refused calls: callee, native, where the call starts.
fn refused(calls: &SubjectCalls) -> Vec<(&str, &str, u32)> {
    calls
        .refused()
        .map(|(callee, native, span)| (callee, native, span.start))
        .collect()
}

// ── What a function reaches ───────────────────────────

#[test]
fn a_function_reading_the_subject_is_refused_where_a_system_calls_it() {
    let mut calls = declaring(&["Where", "Plain"]);
    body(&mut calls, "Where", &[NATIVE]);
    body(&mut calls, "Plain", &["Log"]);
    let system = BehaviorScope::of_system();
    calls.note("Plain", at(10), &system);
    calls.note("Where", at(20), &system);
    assert_eq!(refused(&calls), [("Where", NATIVE, 20)]);
}

#[test]
fn a_chain_of_functions_reaches_the_native_its_last_one_calls() {
    let mut calls = declaring(&["First", "Second", "Third", "Plain"]);
    body(&mut calls, "First", &["Plain", "Second"]);
    body(&mut calls, "Second", &["Third", "Plain"]);
    body(&mut calls, "Third", &[NATIVE]);
    body(&mut calls, "Plain", &[]);
    calls.note("First", at(10), &BehaviorScope::of_system());
    assert_eq!(refused(&calls), [("First", NATIVE, 10)]);
}

#[test]
fn a_cycle_of_functions_ends_and_reaches_what_one_of_them_reads() {
    let mut calls = declaring(&["Ping", "Pong", "Loop", "Again", "Self"]);
    body(&mut calls, "Ping", &["Pong"]);
    body(&mut calls, "Pong", &["Ping", NATIVE]);
    body(&mut calls, "Loop", &["Again"]);
    body(&mut calls, "Again", &["Loop"]);
    body(&mut calls, "Self", &["Self"]);
    let system = BehaviorScope::of_system();
    calls.note("Loop", at(10), &system);
    calls.note("Self", at(20), &system);
    calls.note("Ping", at(30), &system);
    assert_eq!(refused(&calls), [("Ping", NATIVE, 30)]);
}

/// A declaration's place in the file decides nothing: the function a system
/// calls may be checked after it.
#[test]
fn a_function_checked_after_the_system_calling_it_is_refused_too() {
    let mut calls = declaring(&["Where"]);
    calls.note("Where", at(10), &BehaviorScope::of_system());
    body(&mut calls, "Where", &[NATIVE]);
    assert_eq!(refused(&calls), [("Where", NATIVE, 10)]);
}

// ── What is no call to refuse ─────────────────────────

#[test]
fn a_function_no_system_calls_is_not_refused() {
    let mut calls = declaring(&["Where", "Outer"]);
    body(&mut calls, "Where", &[NATIVE]);
    body(&mut calls, "Outer", &["Where"]);
    assert!(refused(&calls).is_empty());
}

#[test]
fn a_method_named_like_a_free_function_is_no_call_to_it() {
    let mut calls = declaring(&["Where"]);
    body(&mut calls, "Where", &[NATIVE]);
    let mut own = BehaviorScope::of_system();
    own.declare_method("Where", FnInfo::of_params(Vec::new(), Ty::Void, &[]));
    calls.note("Where", at(10), &own);
    assert!(refused(&calls).is_empty());

    calls.note("Where", at(20), &BehaviorScope::of_system());
    assert_eq!(
        refused(&calls),
        [("Where", NATIVE, 20)],
        "a system without the method calls the function"
    );
}

#[test]
fn a_call_outside_a_free_function_and_a_system_is_not_kept() {
    let mut calls = declaring(&["Where", "Plain"]);
    let behavior = BehaviorScope::default();
    body(&mut calls, "Where", &[NATIVE]);
    body(&mut calls, "Plain", &[]);
    calls.note("Where", at(10), &behavior);
    calls.note(NATIVE, at(20), &behavior);
    assert!(refused(&calls).is_empty(), "a behavior has a subject");

    calls.note("Plain", at(30), &BehaviorScope::of_system());
    assert!(
        refused(&calls).is_empty(),
        "the function left last did not make the behavior's calls"
    );
}

#[test]
fn a_system_calling_what_is_no_free_function_is_not_refused() {
    let mut calls = declaring(&["Where"]);
    body(&mut calls, "Where", &[NATIVE]);
    let system = BehaviorScope::of_system();
    calls.note(NATIVE, at(10), &system);
    calls.note("Unknown", at(20), &system);
    assert!(refused(&calls).is_empty());
}

/// The script's own comes first, though the name is reported at its declaration.
#[test]
fn a_function_named_like_a_native_is_called_in_its_place() {
    let mut calls = declaring(&[NATIVE, "Where"]);
    body(&mut calls, NATIVE, &[]);
    body(&mut calls, "Where", &[NATIVE]);
    calls.note("Where", at(10), &BehaviorScope::of_system());
    assert!(refused(&calls).is_empty());
}

// ── Order ─────────────────────────────────────────────

#[test]
fn refused_calls_come_in_the_order_called_one_per_call() {
    let mut calls = declaring(&["Near", "Where"]);
    let system = BehaviorScope::of_system();
    calls.note("Where", at(30), &system);
    calls.note("Near", at(10), &system);
    calls.note("Where", at(20), &BehaviorScope::of_system());
    body(&mut calls, "Near", &["Where"]);
    body(&mut calls, "Where", &[NATIVE]);

    let expected = [
        ("Where", NATIVE, 30),
        ("Near", NATIVE, 10),
        ("Where", NATIVE, 20),
    ];
    assert_eq!(refused(&calls), expected);
    assert_eq!(refused(&calls), expected, "asking changes nothing");
}
