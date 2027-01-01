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

//! What one declaration leaves to the next: nothing. A behavior's methods,
//! fields, states and calls are its own, a state's are the state's, and a
//! system's having no subject ends with it.

use super::{accepts, check_errors, note_for};

/// What reading the entity says in a system.
const NO_SUBJECT: &str = "`this` names the entity a behavior is attached to, and a system has none";

// ── Methods ───────────────────────────────────────────

#[test]
fn a_behaviors_method_is_unknown_in_the_declarations_after_it() {
    let first = "behavior A { int Act() { return 1; } void Go() { Act(); } }";
    for next in [
        "behavior B { void Go() { Act(); } }",
        "system S { void Update(float dt) { Act(); } }",
        "fn void F() { Act(); }",
    ] {
        assert_eq!(
            check_errors(&format!("{first} {next}")),
            ["`Act` is not declared"],
            "in {next}"
        );
    }
}

#[test]
fn a_systems_method_is_unknown_in_the_declarations_after_it() {
    let first = "system S { int Act() { return 1; } void Update(float dt) { Act(); } }";
    for next in [
        "behavior B { void Go() { Act(); } }",
        "system T { void Update(float dt) { Act(); } }",
        "fn void F() { Act(); }",
    ] {
        assert_eq!(
            check_errors(&format!("{first} {next}")),
            ["`Act` is not declared"],
            "in {next}"
        );
    }
}

/// The message tells a behavior's method called on `this` from a name no
/// behavior in scope declares.
#[test]
fn a_method_called_on_this_is_named_as_one_in_its_behavior_only() {
    assert_eq!(
        check_errors(
            "behavior A { void Act() { } void Go() { this.Act(); } }
             behavior B { void Go() { this.Act(); } }"
        ),
        [
            "`Act` is a method of `A`: call it by name — `Act()`",
            "an entity has no method `Act`",
        ]
    );
}

#[test]
fn a_states_method_called_on_this_is_named_as_one_inside_the_state_only() {
    assert_eq!(
        check_errors(
            "behavior A {
                 state Idle { void Act() { } void Go() { this.Act(); } }
                 void Below() { this.Act(); }
             }"
        ),
        [
            "`Act` is a method of `A`: call it by name — `Act()`",
            "an entity has no method `Act`",
        ]
    );
}

/// The signature checked is the method's inside the behavior declaring it, the
/// free function's before and after.
#[test]
fn a_method_shadows_the_free_function_of_its_name_in_its_behavior_only() {
    assert_eq!(
        check_errors(
            "behavior Before { void Go() { Act(1); Act(\"text\"); } }
             behavior A {
                 void Act(string s) { }
                 void Go() { Act(\"text\"); Act(1); }
             }
             behavior After { void Go() { Act(1); Act(\"text\"); } }
             fn void Act(int n) { }
             fn void F() { Act(1); Act(\"text\"); }"
        ),
        [
            "expected `int`, found `string`",
            "expected `string`, found `int`",
            "expected `int`, found `string`",
            "expected `int`, found `string`",
        ]
    );
}

#[test]
fn a_states_method_shadows_the_behaviors_and_the_free_function_in_that_state_only() {
    assert_eq!(
        check_errors(
            "fn void Act(int n) { }
             behavior A {
                 void Act(string s) { }
                 void Above() { Act(true); }
                 state Idle {
                     void Act(bool b) { }
                     void Go() { Act(true); Act(\"text\"); Act(1); }
                 }
                 state Run { void Go() { Act(\"text\"); Act(true); } }
                 void Below() { Act(\"text\"); Act(true); }
             }
             behavior B { void Go() { Act(1); Act(true); } }"
        ),
        [
            "expected `string`, found `bool`",
            "expected `bool`, found `string`",
            "expected `bool`, found `int`",
            "expected `string`, found `bool`",
            "expected `string`, found `bool`",
            "expected `int`, found `bool`",
        ]
    );
}

/// A state's method shadows the free function where the behavior has none, and
/// the free function is what the name means again outside.
#[test]
fn a_states_method_shadows_the_free_function_where_the_behavior_has_none() {
    assert_eq!(
        check_errors(
            "fn void Act(int n) { }
             behavior A {
                 state Idle { void Act(bool b) { } void Go() { Act(1); } }
                 state Run { void Go() { Act(1); Act(true); } }
             }"
        ),
        [
            "expected `bool`, found `int`",
            "expected `int`, found `bool`",
        ]
    );
}

#[test]
fn a_method_declared_twice_is_checked_by_its_last_signature() {
    assert_eq!(
        check_errors(
            "behavior A {
                 void Act(int n) { }
                 void Act(string s) { }
                 void Go() { Act(\"text\"); Act(1); }
             }"
        ),
        ["expected `string`, found `int`"]
    );
}

/// A method comes before the engine's function of its name, one reading the
/// subject included: a system calls its own.
#[test]
fn a_method_comes_before_the_native_of_its_name_in_its_declaration_only() {
    assert_eq!(
        check_errors(
            "system S {
                 int Position() { return 1; }
                 void Update(float dt) { int n = Position(); }
             }
             behavior A {
                 int Position() { return 1; }
                 void Go() { int n = Position(); }
             }
             behavior B { void Go() { int n = Position(); } }
             system T { void Update(float dt) { Position(); } }"
        ),
        [
            "expected `int`, found `Vec3`",
            "`Position()` reads the entity a behavior is attached to, and a system has none",
        ]
    );
}

/// `Raise(…)` and `Despawn(…)` are refused as an entity's operations written
/// free, but where the script declares the name.
#[test]
fn a_method_comes_before_the_operation_of_its_name_in_its_behavior_only() {
    assert_eq!(
        check_errors(
            "behavior A {
                 void Raise(int n) { }
                 void Despawn(int n) { }
                 void Go() { Raise(\"text\"); Despawn(\"text\"); }
             }
             behavior B { void Go() { Raise(this, 1); Despawn(this); } }"
        ),
        [
            "expected `int`, found `string`",
            "expected `int`, found `string`",
            "Write `this.Raise(1)`",
            "Write `this.Despawn()`",
        ]
    );
}

#[test]
fn a_free_function_comes_before_the_operation_of_its_name() {
    assert_eq!(
        check_errors(
            "fn void Raise(int n) { }
             behavior A { void Go() { Raise(1); Raise(\"text\"); } }"
        ),
        ["expected `int`, found `string`"]
    );
}

/// The name is refused where it is declared, and a call of it is no second mistake.
#[test]
fn a_method_of_a_reserved_name_is_refused_once_and_called_as_declared() {
    assert_eq!(
        check_errors(
            "behavior A {
                 void Spawn(int n) { }
                 void Go() { Spawn(1); Spawn(\"text\"); }
             }"
        ),
        ["`Spawn` is reserved", "expected `int`, found `string`"]
    );
}

#[test]
fn a_method_named_without_calling_it_is_a_function_in_its_behavior_only() {
    assert_eq!(
        check_errors(
            "behavior A { int Act() { return 1; } void Go() { int n = Act; } }
             behavior B { void Go() { int n = Act; } }"
        ),
        ["`Act` is a function", "`Act` is not declared"]
    );
}

#[test]
fn a_handler_named_like_a_method_is_told_what_the_name_is_in_its_behavior_only() {
    assert_eq!(
        note_for(
            "behavior A { void Act() { } on Act { } }",
            "no event named `Act`"
        ),
        "`Act` is declared, but not as an event"
    );
    assert_eq!(
        note_for(
            "behavior A { void Act() { } } behavior B { on Act { } }",
            "no event named `Act`"
        ),
        "declare it with `event Act(…);`, or import the module declaring it"
    );
}

// ── Fields ────────────────────────────────────────────

#[test]
fn a_field_of_the_previous_behavior_is_not_one_of_the_next() {
    assert_eq!(
        check_errors(
            "behavior A {
                 int health;
                 void Go() { int h = this.health; }
             }
             behavior B {
                 void Go() { int h = this.health; int g = health; }
             }"
        ),
        [
            "`health` is a field of `A`: name it directly",
            "an entity has no field `health`",
            "`health` is not declared",
        ]
    );
}

/// A state's parameters are its fields too.
#[test]
fn a_states_field_is_one_of_its_behavior_inside_the_state_only() {
    assert_eq!(
        check_errors(
            "behavior A {
                 state Idle { int current; void Go() { int c = this.current; } }
                 state Chase(int prey) {
                     void Go() { int p = this.prey; int c = this.current; }
                 }
                 void Below() { int p = this.prey; }
             }"
        ),
        [
            "`current` is a field of `A`: name it directly",
            "`prey` is a field of `A`: name it directly",
            "an entity has no field `current`",
            "an entity has no field `prey`",
        ]
    );
}

// ── States ────────────────────────────────────────────

/// What the previous behavior's state takes is not asked of the next one's
/// `become` either: the unknown name is the only mistake.
#[test]
fn a_state_of_the_previous_behavior_is_not_one_of_the_next() {
    let first = "behavior A {
                     state Idle { void Go() { become Chase(1); } }
                     state Chase(int prey) { }
                 }";
    accepts(first);
    assert_eq!(
        check_errors(&format!(
            "{first} behavior B {{ state Rest {{ void Go() {{ become Chase(\"text\"); }} }} }}"
        )),
        ["no state named `Chase`"]
    );
    assert_eq!(
        check_errors(&format!(
            "{first} behavior B {{ void Go() {{ become Chase(\"text\"); }} }}"
        )),
        ["`become` is only valid inside a behavior with states"]
    );
}

/// A state's parameters are looked at before any method is.
#[test]
fn a_states_refused_default_is_reported_before_a_methods_above_it() {
    assert_eq!(
        check_errors(
            "behavior A {
                 void Act(int n = \"text\") { }
                 state Idle { }
                 state Run(int n = 1) { }
             }"
        ),
        [
            "a state's data is given whole by `become`",
            "expected `int`, found `string`",
        ]
    );
}

#[test]
fn a_state_method_of_the_previous_behavior_is_unknown_in_the_next() {
    assert_eq!(
        check_errors(
            "behavior A {
                 state Run { void Act() { } }
                 state Idle { void Act() { } }
                 void Go() { Act(); }
             }
             behavior B { void Go() { Act(); } }
             fn void F() { Act(); }"
        ),
        [
            "`Act` belongs to states `Run`, `Idle`",
            "`Act` is not declared",
            "`Act` is not declared",
        ]
    );
}

#[test]
fn a_nested_state_is_refused_and_still_checked_in_its_own_scope() {
    assert_eq!(
        check_errors(
            "behavior A {
                 void Act(int n) { }
                 state Outer {
                     int route;
                     void Act(string s) { }
                     state Inner {
                         int step;
                         void Act(bool b) { }
                         void Look() { Act(1); int r = this.route; }
                     }
                     void Go() { Act(true); Look(); int s = this.step; }
                 }
                 void Below() { Act(true); Look(); int r = this.route; }
             }"
        ),
        [
            "state `Inner` is declared inside state `Outer`",
            "expected `bool`, found `int`",
            "`route` is a field of `A`: name it directly",
            "expected `string`, found `bool`",
            "`Look` belongs to state `Inner`",
            "an entity has no field `step`",
            "expected `int`, found `bool`",
            "`Look` belongs to state `Inner`",
            "an entity has no field `route`",
        ]
    );
}

/// Where a nested state's method belongs is known from its outer state on, and
/// `become` reaches the behavior's own states only.
#[test]
fn a_nested_state_is_known_from_its_outer_state_on_and_never_to_become() {
    assert_eq!(
        check_errors(
            "behavior A {
                 void Above() { Look(); }
                 state Outer {
                     void Go() { Look(); become Inner(\"text\"); }
                     state Inner(int n) { void Look() { } }
                 }
                 void Below() { Look(); }
             }"
        ),
        [
            "`Look` is not declared",
            "`Look` belongs to state `Inner`",
            "no state named `Inner`",
            "state `Inner` is declared inside state `Outer`",
            "`Look` belongs to state `Inner`",
        ]
    );
}

#[test]
fn a_state_declaring_a_method_twice_is_named_twice() {
    assert_eq!(
        check_errors(
            "behavior A {
                 state Idle { void Act() { } void Act() { } }
                 void Go() { Act(); }
             }"
        ),
        ["`Act` belongs to states `Idle`, `Idle`"]
    );
}

// ── Calls among members ───────────────────────────────

/// The first behavior's `FixedUpdate` calls its own `Step`; the second's calls
/// nothing, and its `async Step` is no wait of it.
#[test]
fn a_call_of_the_previous_behaviors_member_is_not_one_of_the_next() {
    let calling = "void FixedUpdate(float dt) { Step(); }";
    accepts(&format!(
        "behavior A {{ {calling} void Step() {{ }} }}
         behavior B {{ void FixedUpdate(float dt) {{ }} async void Step() {{ await 1s; }} }}"
    ));
    assert_eq!(
        check_errors(&format!(
            "behavior A {{ {calling} void Step() {{ }} }}
             behavior B {{ {calling} async void Step() {{ await 1s; }} }}"
        )),
        ["`FixedUpdate` may not wait: it calls `Step`, which is `async`"]
    );
}

// ── The subject ───────────────────────────────────────

#[test]
fn a_system_after_a_behavior_refuses_this() {
    assert_eq!(
        check_errors(
            "behavior A { void Go() { Entity me = this; } }
             system S { void Update(float dt) { Entity me = this; } }"
        ),
        [NO_SUBJECT]
    );
}

#[test]
fn a_behavior_after_a_system_has_its_subject() {
    accepts(
        "system S { void Update(float dt) { } }
         behavior A { void Go() { Entity me = this; var at = Position(); } }",
    );
}

/// A free function after a system is told that it has no entity, not that a
/// system has none.
#[test]
fn a_free_function_after_a_system_is_not_told_it_is_one() {
    assert_eq!(
        check_errors(
            "system S { void Update(float dt) { } }
             fn void F() { Entity me = this; }"
        ),
        ["`this` names the entity a behavior is attached to"]
    );
}

/// The refusals of the calls reaching the subject come last, in the order called.
#[test]
fn a_systems_method_shadows_a_function_reading_the_subject_in_that_system_only() {
    assert_eq!(
        check_errors("system S {
                 void Where() { }
                 void Update(float dt) { Where(); Near(); }
             }
             system T { void Update(float dt) { Where(); Entity me = this; } }
             behavior A { void Go() { Where(); Near(); } }
             fn void Near() { Where(); }
             fn void Where() { var at = Position(); }"),
        [
            NO_SUBJECT,
            "`Near` reads the entity a behavior is attached to through `Position()`, and a system has none",
            "`Where` reads the entity a behavior is attached to through `Position()`, and a system has none",
        ]
    );
}

/// A name the engine has is refused where it is declared, and what the body
/// reads is still asked of the systems calling it.
#[test]
fn a_function_refused_for_its_name_is_refused_to_a_system_for_what_it_reads() {
    assert_eq!(
        check_errors("fn float Abs(float x) { var at = Position(); return x; }
             system S { void Update(float dt) { float a = Abs(dt); } }"),
        [
            "`Abs` is already an engine function",
            "`Abs` reads the entity a behavior is attached to through `Position()`, and a system has none",
        ]
    );
}
