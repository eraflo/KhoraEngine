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

//! What a value starts at when nothing was written: one rule, decided by the
//! written type.
//!
//! `T x;`, a behavior field and a state datum without a default all start at
//! their type's zero — `0`, `0.0`, `false`, `""`, `null`. A type with no zero
//! (`Entity`, an engine type, a struct) is refused as a local, where nothing
//! could ever give it a value before it is read; as a field or a state datum an
//! engine type starts at its neutral value — `Vec3(0, 0, 0)`, the identity
//! rotation — and an `Entity`, which has none, is refused: `Entity?` starts at
//! `null`.

use crate::support::{build, call, checked, instance, try_run};
use khora_core::math::{Quaternion, Vec3};
use khora_script::arena::Persisted;
use khora_script::vm::Value;
use khora_script::Diagnostic;

/// **A local with no zero needs a value.** `Entity` has none (index 0 is a
/// real entity), nor has an engine type (`Quat`'s identity is not four
/// zeroes) nor a struct: declaring one without an initialiser is refused,
/// naming the local and its type.
#[test]
fn a_type_with_no_zero_needs_an_initialiser() {
    let cases = [
        ("Entity e;", "e", "Entity"),
        ("Vec2 w;", "w", "Vec2"),
        ("Vec3 v;", "v", "Vec3"),
        ("Vec4 h;", "h", "Vec4"),
        ("Quat q;", "q", "Quat"),
        ("Color c;", "c", "Color"),
        ("Loot l;", "l", "Loot"),
    ];
    for (declaration, name, ty) in cases {
        let source = format!(
            "struct Loot {{ int value; }}
             fn void F() {{ {declaration} }}"
        );
        let wanted = format!("`{name}` needs a value — `{ty}` has no default");
        let found = checked(&source);
        assert!(
            found
                .iter()
                .any(|d| d.is_error() && d.message.contains(&wanted)),
            "`{declaration}`: expected an error containing {wanted:?}, got {found:?}"
        );
    }

    // Inside a behavior's member too — the rule is the local's, not the item's.
    let found = checked("behavior Guard { void Update(float dt) { Entity prey; } }");
    assert!(
        found.iter().any(|d| d.is_error()
            && d.message
                .contains("`prey` needs a value — `Entity` has no default")),
        "in a member: got {found:?}"
    );

    // An optional of a type with no zero has one: `null`.
    let found = checked("fn void F() { Entity? e; Vec3? v; }");
    assert!(
        !found.iter().any(Diagnostic::is_error),
        "`Entity? e;` starts at null and needs no value: {found:?}"
    );

    // And every type with a zero reads it back.
    let program = build(
        r#"fn int I() { int i; return i; }
           fn bool B() { bool b; return b; }
           fn bool S() { string s; return s == ""; }
           fn int? O() { int? o; return o; }
           fn Entity? E() { Entity? e; return e; }
           fn float F() { float f; return f; }
           fn Duration D() { Duration d; return d; }
           fn Angle A() { Angle a; return a; }"#,
    );
    let expected = [
        ("I", Value::Int(0)),
        ("B", Value::Bool(false)),
        ("S", Value::Bool(true)),
        ("O", Value::Null),
        ("E", Value::Null),
        ("F", Value::Float(0.0)),
        ("D", Value::Float(0.0)),
        ("A", Value::Float(0.0)),
    ];
    let wrong: Vec<String> = expected
        .iter()
        .filter_map(|(function, wanted)| {
            let got = try_run(&program, function, &[]);
            (got.as_ref() != Ok(wanted))
                .then(|| format!("`{function}`: expected {wanted:?}, got {got:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// **The zero is the declaration's, every time it runs.** A local declared in
/// a loop body starts at zero on each pass, not at what the last pass left.
#[test]
fn a_local_without_initialiser_starts_at_zero_on_every_pass() {
    let program = build(
        "fn int F() {
             int total = 0;
             for (int i = 0; i < 3; i = i + 1) {
                 int n;
                 n = n + 1;
                 total = total + n;
             }
             return total;
         }",
    );

    assert_eq!(try_run(&program, "F", &[]), Ok(Value::Int(3)));
}

/// **A field takes the same rule as a local.** `bool armed;` starts `false`,
/// `int? best;` `null`, `int`, `float` and `string` their zeroes. An engine
/// type with no zero starts at its neutral value, and `Entity? target;` at
/// `null` — a fresh instance holds no unset field.
#[test]
fn a_field_without_default_starts_at_its_zero() {
    let program = build(
        r#"behavior Turret {
               bool armed;
               int? best;
               int shots;
               float heat;
               string label;
               Entity? target;
               Vec3 aim;
               Quat turn;

               bool Armed() { return armed; }
               int? Best() { return best; }
               int Shots() { return shots; }
               float Heat() { return heat; }
               bool Unlabelled() { return label == ""; }
           }"#,
    );
    let mut host = instance(&program, "Turret");

    let expected = [
        ("Armed", Value::Bool(false)),
        ("Best", Value::Null),
        ("Shots", Value::Int(0)),
        ("Heat", Value::Float(0.0)),
        ("Unlabelled", Value::Bool(true)),
    ];
    let wrong: Vec<String> = expected
        .iter()
        .filter_map(|(member, wanted)| {
            let got = call(&program, "Turret", member, &[], &mut host);
            (got.as_ref() != Ok(wanted))
                .then(|| format!("`{member}`: expected {wanted:?}, got {got:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    // The types with no zero start at their neutral value, or `null`.
    let layout = program.layout("Turret").expect("a layout");
    let neutral = [
        ("target", Value::Null),
        ("aim", Value::Vec3(Vec3::new(0.0, 0.0, 0.0))),
        ("turn", Value::Quat(Quaternion::IDENTITY)),
    ];
    for (field, wanted) in neutral {
        let slot = layout.slot_of(field).expect("a declared field");
        assert_eq!(
            host.fields.get(slot),
            Some(&Persisted::Scalar(wanted)),
            "`{field}` starts at its neutral value"
        );
    }
}

/// **A state's datum too**, whether the state is the first one (entered when
/// the instance is created) or one a `become` enters.
#[test]
fn a_state_datum_without_default_starts_at_its_zero() {
    let program = build(
        r#"behavior Door {
               state Closed {
                   bool locked;
                   int? key;
                   bool Locked() { return locked; }
                   int? Key() { return key; }
                   void Open() { become Opened; }
               }
               state Opened {
                   bool wide;
                   int swings;
                   bool Wide() { return wide; }
                   int Swings() { return swings; }
               }
           }"#,
    );
    let mut host = instance(&program, "Door");

    assert_eq!(
        call(&program, "Door", "Locked", &[], &mut host),
        Ok(Value::Bool(false)),
        "the first state's `bool` datum"
    );
    assert_eq!(
        call(&program, "Door", "Key", &[], &mut host),
        Ok(Value::Null)
    );

    call(&program, "Door", "Open", &[], &mut host).expect("`become` runs");
    assert_eq!(
        call(&program, "Door", "Wide", &[], &mut host),
        Ok(Value::Bool(false)),
        "a `bool` datum of a state entered by `become`"
    );
    assert_eq!(
        call(&program, "Door", "Swings", &[], &mut host),
        Ok(Value::Int(0))
    );
}
