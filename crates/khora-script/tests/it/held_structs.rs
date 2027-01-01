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

//! A struct a suspended body holds outlives the frame it was built in.
//!
//! The arena is emptied between frames; a body stopped at an `await`, a fuel
//! cut or a save is not finished with its structs. Each must read back as
//! itself — its fields, the arrays and text inside it — never as whatever the
//! next frame built at the same index, and never as a fault. A save writes it
//! by name (`FrozenValue::Struct { name, fields }`), so a load into code that
//! edited the struct matches its fields by name.

use crate::support::{build, finish_shown, next_frame, occupied_host, start, stopped};
use khora_core::script::{FrozenMachine, FrozenValue, PendingBody};
use khora_script::vm::{resume, ResumeTier};
use khora_script::{Host, Machine};

/// Structs built before an `await`, read after it — scalars and a default,
/// text built while running, and an array of structs with a copy of one of
/// them — with other structs built after it in the frame that resumes.
const GUARD: &str = r#"struct Pair { int a; int b = 5; }
                       struct Loot { int value; string label = "x"; }
                       struct Pack { Loot[] items; }
                       behavior Guard {
                           async int Sum() {
                               Pair p = Pair { a: 3 };
                               await 1.0s;
                               Pair noise = Pair { a: 70, b: 70 };
                               return p.a * 100 + p.b * 10;
                           }
                           async string Label() {
                               Loot l = Loot { value: 1, label: "a" + TextTail() };
                               await 1.0s;
                               Loot noise = Loot { value: 2, label: "zz" + TextTail() };
                               return l.label;
                           }
                           async int Nested() {
                               Pack p = Pack { items: [Loot { value: 1 }, Loot { value: 2 }] };
                               Loot first = p.items[0];
                               await 1.0s;
                               first.value = 50;
                               Pack noise = Pack { items: [Loot { value: 9 }] };
                               return p.items[0].value * 100 + p.items[1].value * 10 + first.value * 1000 + p.items[0].label.Length;
                           }
                       }"#;

const EXPECTED: [(&str, &str); 3] = [
    ("Guard.Sum", "350"),
    ("Guard.Label", "abcd"),
    ("Guard.Nested", "50121"),
];

// ─── `await` ────────────────────────────────────────────────────────────────

/// **B3 for structs.** A struct held across an `await` reads back as itself
/// in the frame that resumes — after a reset arena, and in another host's
/// arena holding other objects at the same indices. Two names for two copies
/// stay two copies.
#[test]
fn a_struct_survives_an_await() {
    let program = build(GUARD);
    let mut wrong = Vec::new();
    for (function, wanted) in EXPECTED {
        let mut host = Host::new();
        let mut machine = stopped(&program, function, &[], &mut host);
        next_frame(&mut host);
        let got = finish_shown(&mut machine, &program, &mut host, u64::MAX);
        if got.as_deref() != Ok(wanted) {
            wrong.push(format!("`{function}` after a reset arena: {got:?}"));
        }

        let mut first = Host::new();
        let mut machine = stopped(&program, function, &[], &mut first);
        let mut second = occupied_host();
        let got = finish_shown(&mut machine, &program, &mut second, u64::MAX);
        if got.as_deref() != Ok(wanted) {
            wrong.push(format!("`{function}` in another host: {got:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ─── Fuel ───────────────────────────────────────────────────────────────────

/// **Every place a fuel cut can land.** At every slice from 1 to 60, the
/// arena emptied and refilled between slices, each body returns what it
/// returns run whole.
#[test]
fn a_struct_survives_a_fuel_suspension() {
    let program = build(GUARD);
    let mut wrong = Vec::new();
    for (function, wanted) in EXPECTED {
        for slice in 1..=60u64 {
            let mut machine = start(&program, function, &[]);
            let got = finish_shown(&mut machine, &program, &mut Host::new(), slice);
            if got.as_deref() != Ok(wanted) {
                wrong.push(format!("`{function}` at slice {slice}: {got:?}"));
                break;
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ─── Saves ──────────────────────────────────────────────────────────────────

/// Whether any register, at any depth, is written as expired text.
fn contains_expired(values: &[FrozenValue]) -> bool {
    values.iter().any(|value| match value {
        FrozenValue::Expired => true,
        FrozenValue::Array(elements) => contains_expired(elements),
        FrozenValue::Struct { fields, .. } => fields
            .iter()
            .any(|(_, field)| contains_expired(std::slice::from_ref(field))),
        _ => false,
    })
}

/// **A save mid-`await` writes the struct by name.** The frozen register
/// holding `Pair { a: 3 }` is `FrozenValue::Struct` named `Pair`, its fields
/// by name in declaration order, the default included; nothing it holds is
/// written as expired; the machine thawed from the save, in a fresh arena
/// holding other objects, returns what it returns unsaved — and a save of the
/// load is the save.
#[test]
fn a_struct_survives_an_await_and_a_save() {
    let program = build(GUARD);
    let mut host = Host::new();
    let machine = stopped(&program, "Guard.Sum", &[], &mut host);
    let frozen = machine
        .freeze(&program, PendingBody::Sequence)
        .expect("a machine of this program freezes");
    let pair = FrozenValue::Struct {
        name: "Pair".to_owned(),
        fields: vec![
            ("a".to_owned(), FrozenValue::Int(3)),
            ("b".to_owned(), FrozenValue::Int(5)),
        ],
    };
    assert!(
        frozen.registers.contains(&pair),
        "the struct is written by name: {:?}",
        frozen.registers
    );

    let mut wrong = Vec::new();
    for (function, wanted) in EXPECTED {
        let mut host = Host::new();
        let machine = stopped(&program, function, &[], &mut host);
        let frozen = machine
            .freeze(&program, PendingBody::Sequence)
            .expect("a machine of this program freezes");
        if contains_expired(&frozen.registers) {
            wrong.push(format!(
                "`{function}`: something it held was written as expired: {:?}",
                frozen.registers
            ));
        }
        let json = serde_json::to_string(&frozen).expect("serialises");
        let loaded: FrozenMachine = serde_json::from_str(&json).expect("parses");
        if loaded != frozen {
            wrong.push(format!("`{function}`: the save was not carried whole"));
        }
        let Some(mut thawed) = Machine::thaw(&loaded, &program) else {
            wrong.push(format!("`{function}`: did not thaw into its own program"));
            continue;
        };
        let got = finish_shown(&mut thawed, &program, &mut occupied_host(), u64::MAX);
        if got.as_deref() != Ok(wanted) {
            wrong.push(format!("`{function}` thawed: {got:?}"));
        }
        let again = Machine::thaw(&loaded, &program)
            .and_then(|thawed| thawed.freeze(&program, PendingBody::Sequence));
        if again.as_ref() != Some(&frozen) {
            wrong.push(format!("`{function}`: a save of its load differs"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The machine itself, serialised as a pending sequence holds it, carries the
/// structs it owns.
#[test]
fn a_serialised_machine_mid_await_keeps_its_structs() {
    let program = build(GUARD);
    let mut wrong = Vec::new();
    for (function, wanted) in EXPECTED {
        let mut host = Host::new();
        let machine = stopped(&program, function, &[], &mut host);
        let json = serde_json::to_string(&machine).expect("a machine serialises");
        let mut loaded: Machine = serde_json::from_str(&json).expect("and parses");
        let got = finish_shown(&mut loaded, &program, &mut occupied_host(), u64::MAX);
        if got.as_deref() != Ok(wanted) {
            wrong.push(format!("`{function}`: {got:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ─── Resume tiers ───────────────────────────────────────────────────────────

/// **Rebuilt.** Code after the `await` changed, so the frame is laid out again
/// at its site — and the struct it held is carried by value.
#[test]
fn a_rebuilt_frame_keeps_its_held_structs() {
    let original = build(GUARD);
    let mut host = Host::new();
    let machine = stopped(&original, "Guard.Sum", &[], &mut host);
    let frozen = machine
        .freeze(&original, PendingBody::Sequence)
        .expect("freezes");

    let edited = build(&GUARD.replace(
        "return p.a * 100 + p.b * 10;",
        "return p.a * 1000 + p.b * 10;",
    ));
    let (mut resumed, tier) = resume(&frozen, original.fingerprint(), &edited)
        .unwrap_or_else(|abandoned| panic!("abandoned: {abandoned:?}"));
    assert_eq!(tier, ResumeTier::Rebuilt, "the premise");
    assert_eq!(
        finish_shown(&mut resumed, &edited, &mut occupied_host(), u64::MAX),
        Ok("3050".to_owned())
    );
}

/// **A held struct follows an edit of its struct by field name.** `Pair`
/// gained `c`, declared between `a` and `b`: the frame rebuilt at its `await`
/// reads `a` and `b` as they were saved — not shifted one slot along — and
/// the new field takes its declared default.
#[test]
fn a_held_struct_matches_an_edited_struct_by_field_name() {
    let original = build(GUARD);
    let mut host = Host::new();
    let machine = stopped(&original, "Guard.Sum", &[], &mut host);
    let frozen = machine
        .freeze(&original, PendingBody::Sequence)
        .expect("freezes");

    let edited = build(
        &GUARD
            .replace(
                "struct Pair { int a; int b = 5; }",
                "struct Pair { int a; int c = 4; int b = 5; }",
            )
            .replace(
                "return p.a * 100 + p.b * 10;",
                "return p.a * 100 + p.b * 10 + p.c;",
            ),
    );
    let (mut resumed, tier) = resume(&frozen, original.fingerprint(), &edited)
        .unwrap_or_else(|abandoned| panic!("abandoned: {abandoned:?}"));
    assert_eq!(
        tier,
        ResumeTier::Rebuilt,
        "the frame is rebuilt at its site"
    );
    assert_eq!(
        finish_shown(&mut resumed, &edited, &mut occupied_host(), u64::MAX),
        Ok("354".to_owned())
    );
}
