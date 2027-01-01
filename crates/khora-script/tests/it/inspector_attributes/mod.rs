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

//! The inspector attributes of a field: `[Range(min, max)]`,
//! `[Tooltip("…")]`, `[Header("…")]`.
//!
//! They are written before a field of a `component`, a `behavior` or a
//! `system` — the fields the inspector shows. A range takes two bounds of the
//! field's own kind (integers on an `int`, numbers on a `float`, durations on
//! a `Duration`, angles on an `Angle`, the element's kind on an optional or an
//! array of one), not empty, holding the field's constant default. A tooltip
//! and a header take one non-blank text each. Each is given at most once; a
//! struct's field and a state's field take none. A refusal sits on the
//! attribute and names what to write.
//!
//! What was declared travels as the field's `hints` in the program's
//! declarations, the range in the field's stored unit — seconds, radians —
//! and nothing the program runs changes with it.

mod carried;
mod merge;
mod parse_recovery;
mod placement;
mod range_defaults;
mod refusals;
mod texts;

use crate::support::{declared, declared_field};
use khora_core::script::FieldHints;
use khora_script::vm::Program;

/// A struct every host declares, so a field may hold one.
const LOOT: &str = "struct Loot { int value = 1; }";

/// `field` written on a component, beside a field without attributes.
fn on_component(field: &str) -> String {
    format!(
        "{LOOT}
component Stats {{
    {field}
    int other = 0;
}}"
    )
}

/// `field` written on a behavior, beside a field without attributes and an
/// `Update`.
fn on_behavior(field: &str) -> String {
    format!(
        "{LOOT}
behavior Guard {{
    {field}
    int other = 0;
    void Update(float dt) {{ other += 1; }}
}}"
    )
}

/// `field` written on a system, beside a field without attributes and an
/// `Update`.
fn on_system(field: &str) -> String {
    format!(
        "{LOOT}
system Sweeper {{
    {field}
    int other = 0;
    void Update(float dt) {{ other += 1; }}
}}"
    )
}

/// What an item is, how to write a field on it, and the name of the
/// component it declares.
type Host = (&'static str, fn(&str) -> String, &'static str);

/// Every item whose fields the inspector shows.
const HOSTS: [Host; 3] = [
    ("component", on_component, "Stats"),
    ("behavior", on_behavior, "Guard"),
    ("system", on_system, "Sweeper"),
];

/// The hints the component `component` carries for its field `name`.
fn hints<'p>(program: &'p Program, component: &str, name: &str) -> &'p FieldHints {
    &declared_field(declared(program, component), name).hints
}
