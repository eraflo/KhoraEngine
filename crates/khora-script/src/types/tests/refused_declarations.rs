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

//! Declarations refused where they are written: a name given twice in one list
//! of states or parameters, and a state declared inside another.

use super::{accepts, errors};
use crate::lexer::lex;
use crate::parser::parse;

/// Each diagnostic of `source`: its message, its note and the text it points at.
fn reported(source: &str) -> Vec<(String, String, String)> {
    let parsed = parse(lex(source).tokens);
    assert!(!parsed.has_errors(), "{:?}", parsed.diagnostics);
    (super::check(&parsed.module).diagnostics.into_iter())
        .map(|d| {
            let at = source[d.span.start as usize..d.span.end as usize].to_owned();
            (d.message, d.note.unwrap_or_default(), at)
        })
        .collect()
}

/// **Two states of one name are refused, and `become` is checked against the first**, the one
/// a program would enter.
#[test]
fn a_state_declared_twice_is_refused_and_become_reads_the_first() {
    let source = "behavior A {
         state Idle { void Go() { become Run(1); become Run(\"text\"); } }
         state Run(int speed) { }
         state Run(string way) { }
     }";

    assert_eq!(
        errors(source),
        [
            "state `Run` is declared twice",
            "expected `int`, found `string`",
        ]
    );
    let (_, note, at) = reported(source).remove(0);
    assert_eq!(at, "Run");
    assert_eq!(
        note,
        "a behavior's states are told apart by name: rename one of them"
    );
}

/// Each repeat is reported, whatever its parameters, and the first state is one like another.
#[test]
fn every_repeat_of_a_state_is_reported() {
    assert_eq!(
        errors("behavior A { state Idle { } state Run { } state Idle { } state Idle { } }"),
        [
            "state `Idle` is declared twice",
            "state `Idle` is declared twice",
        ]
    );
}

#[test]
fn two_behaviors_may_each_have_a_state_of_one_name() {
    accepts("behavior A { state Idle { } } behavior B { state Idle { } }");
}

/// **A state inside a state is refused**: nothing enters it, so nothing in it would run. What it
/// holds is still checked.
#[test]
fn a_state_inside_a_state_is_refused() {
    let source = "behavior A {
         int n = 0;
         state Outer { state Inner { void Update(float dt) { n += true; } } }
     }";

    let found = reported(source);

    assert_eq!(
        found[0],
        (
            "state `Inner` is declared inside state `Outer`".to_owned(),
            "a behavior is in one state at a time: declare it beside `Outer`, and enter it with `become`".to_owned(),
            "Inner".to_owned(),
        )
    );
    assert_eq!(found.len(), 2, "its body too: {found:?}");
}

/// Each names the state it is written in, however deep.
#[test]
fn a_state_two_levels_deep_names_the_one_around_it() {
    assert_eq!(
        errors("behavior A { state One { state Two { state Three { } } } }"),
        [
            "state `Two` is declared inside state `One`",
            "state `Three` is declared inside state `Two`",
        ]
    );
}

/// **Two parameters of one name are refused**, wherever parameters are written, once for each
/// list.
#[test]
fn a_parameter_declared_twice_is_refused_in_every_list() {
    for source in [
        "fn void F(int a, int b, int a) { }",
        "behavior A { void F(int a, int a) { } }",
        "behavior A { state Idle { void F(int a, int a) { } } }",
        "behavior A { state Idle { } state Run(int a, int a) { } }",
        "event Hit(int a, int a);",
        "event Hit(int n, int m); behavior A { on Hit(int a, int a) { } }",
        "struct V { int x; static V operator +(V a, V a) { return a; } }",
        "system S { void F(int a, int a) { } }",
    ] {
        let found = reported(source);
        assert_eq!(found.len(), 1, "{source}: {found:?}");
        let (message, note, at) = &found[0];
        assert_eq!(message, "parameter `a` is declared twice", "{source}");
        assert_eq!(
            note, "only one of them could be read: rename the other",
            "{source}"
        );
        assert!(at.contains('a'), "{source}: at {at:?}");
    }
}

/// Two lists are apart, and a parameter may have the name of a field, which it hides.
#[test]
fn a_parameter_may_have_the_name_of_another_list_or_of_a_field() {
    accepts("behavior A { int a = 0; void F(int a) { } void G(int a) { } }");
}

/// **A default built by an engine type's constructor is the value, whatever the scope calls by
/// that name**: a behavior's field, a state's, inside an array too. Called in a body, the name
/// is the method's.
#[test]
fn an_engine_value_as_a_default_is_no_call_to_a_method_of_its_name() {
    accepts(
        "behavior A {
             Vec3 at = Vec3(1.0, 2.0, 3.0);
             Vec3[] path = [Vec3(0.0, 0.0, 1.0)];
             int Vec3(int a) { return a; }
             state Idle { Vec3 seen = Vec3(0.0, 1.0, 0.0); }
             void Go() { int n = Vec3(1); }
         }",
    );
}

/// **A function named without being called is shown its call, by its own name.**
#[test]
fn a_function_named_without_a_call_is_shown_its_call() {
    let found = reported("fn int Speed() { return 1; } fn void F() { int x = Speed; }");

    assert_eq!(
        found,
        [(
            "`Speed` is a function".to_owned(),
            "call it: `Speed(…)`".to_owned(),
            "Speed".to_owned(),
        )]
    );
}
