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

//! What one behavior's scope holds: a state's own names first and gone once it
//! is left, and each member's calls by qualified name.

use crate::types::behavior_scope::BehaviorScope;
use crate::types::{FnInfo, Ty};

/// A method taking nothing and returning `result`, which tells it from others.
fn returning(result: Ty) -> FnInfo {
    FnInfo::of_params(Vec::new(), result, &[])
}

/// What the method `name` means in `scope` returns, `None` where it is unknown.
fn result_of(scope: &BehaviorScope, name: &str) -> Option<Ty> {
    scope.method(name).map(|info| info.result.clone())
}

/// The members `member` calls, sorted.
fn calls(scope: &BehaviorScope, member: &str) -> Vec<String> {
    let mut calls: Vec<String> = scope.calls_of(member).map(str::to_owned).collect();
    calls.sort();
    calls
}

// ── Methods ───────────────────────────────────────────

#[test]
fn a_states_method_comes_before_the_behaviors_until_the_state_is_left() {
    let mut scope = BehaviorScope::default();
    scope.declare_method("Act", returning(Ty::Int));
    scope.declare_method("Help", returning(Ty::Str));

    scope.enter("Patrol");
    assert_eq!(
        result_of(&scope, "Act"),
        Some(Ty::Int),
        "the behavior's, while the state declares none"
    );
    scope.declare_method("Act", returning(Ty::Float));
    scope.declare_method("Look", returning(Ty::Bool));
    assert_eq!(result_of(&scope, "Act"), Some(Ty::Float));
    assert_eq!(result_of(&scope, "Look"), Some(Ty::Bool));
    assert_eq!(result_of(&scope, "Help"), Some(Ty::Str));

    scope.leave();
    assert_eq!(result_of(&scope, "Act"), Some(Ty::Int));
    assert_eq!(result_of(&scope, "Look"), None);
    assert_eq!(result_of(&scope, "Help"), Some(Ty::Str));
}

#[test]
fn a_method_declared_twice_has_its_last_signature() {
    let mut scope = BehaviorScope::default();
    scope.declare_method("Act", returning(Ty::Int));
    scope.declare_method("Act", returning(Ty::Float));
    assert_eq!(result_of(&scope, "Act"), Some(Ty::Float));

    scope.enter("Patrol");
    scope.declare_method("Act", returning(Ty::Bool));
    scope.declare_method("Act", returning(Ty::Str));
    assert_eq!(result_of(&scope, "Act"), Some(Ty::Str));
}

// ── Fields ────────────────────────────────────────────

#[test]
fn a_field_of_a_state_leaves_with_it() {
    let mut scope = BehaviorScope::default();
    scope.declare_field("health");
    scope.declare_field("speed");

    scope.enter("Patrol");
    scope.declare_field("current");
    scope.declare_field("speed");
    assert!(scope.has_field("current"));
    assert!(scope.has_field("health"), "the behavior's is seen from it");

    scope.leave();
    assert!(!scope.has_field("current"));
    assert!(scope.has_field("health"));
    assert!(
        scope.has_field("speed"),
        "the behavior's own stays when a state's namesake leaves"
    );
}

#[test]
fn a_state_entered_again_starts_with_no_names() {
    let mut scope = BehaviorScope::default();
    scope.enter("Patrol");
    scope.declare_field("current");
    scope.declare_method("Act", returning(Ty::Int));
    scope.leave();

    scope.enter("Patrol");
    assert!(!scope.has_field("current"));
    assert_eq!(result_of(&scope, "Act"), None);
}

// ── Nested states ─────────────────────────────────────

#[test]
fn nested_states_look_outward_one_by_one() {
    let mut scope = BehaviorScope::default();
    scope.declare_field("health");
    scope.declare_method("Act", returning(Ty::Int));
    scope.enter("Outer");
    scope.declare_field("route");
    scope.declare_method("Act", returning(Ty::Float));
    scope.declare_method("Look", returning(Ty::Str));
    scope.enter("Inner");
    scope.declare_field("step");
    scope.declare_method("Act", returning(Ty::Bool));

    assert_eq!(result_of(&scope, "Act"), Some(Ty::Bool));
    assert_eq!(
        result_of(&scope, "Look"),
        Some(Ty::Str),
        "the outer state's"
    );
    assert!(scope.has_field("step") && scope.has_field("route") && scope.has_field("health"));

    scope.leave();
    assert_eq!(result_of(&scope, "Act"), Some(Ty::Float));
    assert!(!scope.has_field("step"));
    assert!(scope.has_field("route") && scope.has_field("health"));

    scope.leave();
    assert_eq!(result_of(&scope, "Act"), Some(Ty::Int));
    assert_eq!(result_of(&scope, "Look"), None);
    assert!(!scope.has_field("route"));
    assert!(scope.has_field("health"));
}

// ── States ────────────────────────────────────────────

#[test]
fn a_state_is_known_with_what_it_takes_wherever_the_scope_is() {
    let mut scope = BehaviorScope::default();
    scope.declare_state("Idle", returning(Ty::Void));
    let chase = FnInfo {
        params: vec![Ty::Entity],
        ..returning(Ty::Void)
    };
    scope.declare_state("Chase", chase);
    let taken = |scope: &BehaviorScope, state: &str| scope.state(state).map(|s| s.params.clone());

    assert_eq!(taken(&scope, "Idle"), Some(Vec::new()));
    assert_eq!(taken(&scope, "Chase"), Some(vec![Ty::Entity]));
    assert_eq!(taken(&scope, "Flee"), None);

    scope.enter("Flee");
    assert_eq!(taken(&scope, "Chase"), Some(vec![Ty::Entity]));
    assert_eq!(taken(&scope, "Flee"), None, "entering declares no state");
    scope.leave();
    assert_eq!(taken(&scope, "Chase"), Some(vec![Ty::Entity]));
}

#[test]
fn the_states_with_a_method_keep_declaration_order_after_leaving_too() {
    let mut scope = BehaviorScope::default();
    scope.declare_state_method("Run", "Act");
    scope.declare_state_method("Idle", "Act");
    scope.declare_state_method("Idle", "Look");
    assert_eq!(scope.states_with("Act"), ["Run", "Idle"]);
    assert_eq!(scope.states_with("Look"), ["Idle"]);
    assert!(scope.states_with("Help").is_empty());

    scope.enter("Run");
    scope.declare_state_method("Deep", "Act");
    scope.leave();
    assert_eq!(scope.states_with("Act"), ["Run", "Idle", "Deep"]);
    assert_eq!(scope.states_with("Look"), ["Idle"]);
}

/// A refusal lists the states as they were declared, a repeat included.
#[test]
fn a_state_is_listed_once_per_declaration_of_the_method() {
    let mut scope = BehaviorScope::default();
    scope.declare_state_method("Idle", "Act");
    scope.declare_state_method("Idle", "Act");
    assert_eq!(scope.states_with("Act"), ["Idle", "Idle"]);
}

/// A state's method is in scope inside its state only; knowing which state
/// holds it does not make it callable.
#[test]
fn a_method_recorded_with_its_state_is_not_in_scope() {
    let mut scope = BehaviorScope::default();
    scope.declare_state_method("Idle", "Act");
    assert_eq!(result_of(&scope, "Act"), None);
    scope.enter("Idle");
    assert_eq!(result_of(&scope, "Act"), None);
}

// ── Calls ─────────────────────────────────────────────

#[test]
fn a_call_between_a_states_methods_is_keyed_by_the_state_on_both_sides() {
    let mut scope = BehaviorScope::default();
    scope.declare_method("Act", returning(Ty::Void));
    scope.declare_method("Update", returning(Ty::Void));
    for state in ["Idle", "Run"] {
        scope.enter(state);
        scope.declare_method("Act", returning(Ty::Void));
        scope.declare_method("Update", returning(Ty::Void));
        scope.note_call("Update", "Act");
        scope.leave();
    }

    assert_eq!(calls(&scope, "Idle.Update"), ["Idle.Act"]);
    assert_eq!(calls(&scope, "Run.Update"), ["Run.Act"]);
    assert!(calls(&scope, "Update").is_empty());

    scope.note_call("Update", "Act");
    assert_eq!(calls(&scope, "Update"), ["Act"]);
    assert_eq!(calls(&scope, "Idle.Update"), ["Idle.Act"]);
}

#[test]
fn a_call_is_keyed_plainly_for_what_the_state_does_not_declare() {
    let mut scope = BehaviorScope::default();
    scope.declare_method("Help", returning(Ty::Void));
    scope.enter("Patrol");
    scope.declare_method("Act", returning(Ty::Void));
    scope.note_call("Act", "Help");
    scope.note_call("on Hit", "Act");

    assert_eq!(calls(&scope, "Patrol.Act"), ["Help"], "the behavior's");
    assert_eq!(calls(&scope, "on Hit"), ["Patrol.Act"], "a handler's call");
    assert!(calls(&scope, "Act").is_empty());
}

/// Only the state entered last names a member: one of the state around it is
/// keyed as the behavior's.
#[test]
fn a_call_to_the_outer_states_method_is_keyed_plainly() {
    let mut scope = BehaviorScope::default();
    scope.enter("Outer");
    scope.declare_method("Look", returning(Ty::Void));
    scope.enter("Inner");
    scope.declare_method("Act", returning(Ty::Void));
    scope.note_call("Act", "Look");
    assert_eq!(calls(&scope, "Inner.Act"), ["Look"]);

    scope.leave();
    scope.note_call("Look", "Look");
    assert_eq!(calls(&scope, "Outer.Look"), ["Outer.Look"]);
}

#[test]
fn a_member_keeps_each_member_it_calls_once() {
    let mut scope = BehaviorScope::default();
    scope.declare_method("Act", returning(Ty::Void));
    scope.declare_method("Help", returning(Ty::Void));
    scope.note_call("Update", "Help");
    scope.note_call("Update", "Act");
    scope.note_call("Update", "Help");
    assert_eq!(calls(&scope, "Update"), ["Act", "Help"]);
    assert!(calls(&scope, "Act").is_empty());
}

#[test]
fn the_members_called_come_in_the_order_first_called() {
    let mut scope = BehaviorScope::default();
    let called = ["Rest", "Act", "Look", "Dig", "Help"];
    for callee in called.iter().chain(["Look", "Rest"].iter()) {
        scope.note_call("Update", callee);
    }
    assert_eq!(scope.calls_of("Update").collect::<Vec<_>>(), called);
}

// ── The scope itself ──────────────────────────────────

#[test]
fn leaving_outside_a_state_changes_nothing() {
    let mut scope = BehaviorScope::default();
    scope.declare_field("health");
    scope.declare_method("Act", returning(Ty::Int));
    scope.declare_state("Idle", returning(Ty::Void));
    scope.declare_state_method("Idle", "Look");
    scope.note_call("Update", "Act");

    scope.leave();
    scope.leave();

    assert!(scope.has_field("health"));
    assert_eq!(result_of(&scope, "Act"), Some(Ty::Int));
    assert!(scope.state("Idle").is_some());
    assert_eq!(scope.states_with("Look"), ["Idle"]);
    assert_eq!(calls(&scope, "Update"), ["Act"]);

    scope.enter("Idle");
    scope.declare_field("current");
    assert!(scope.has_field("current"));
    scope.leave();
    assert!(!scope.has_field("current"));
}

#[test]
fn only_a_systems_scope_is_a_system() {
    assert!(!BehaviorScope::default().is_system());

    let mut scope = BehaviorScope::of_system();
    assert!(scope.is_system());
    assert!(!scope.has_field("health"));
    scope.enter("Idle");
    assert!(scope.is_system(), "inside a state too");
    scope.leave();
    assert!(scope.is_system());
}
