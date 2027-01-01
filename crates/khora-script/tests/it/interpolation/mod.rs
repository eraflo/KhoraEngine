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

//! String interpolation: `$"hp: {h.current} / {h.max}"`.
//!
//! `$"` opens a string whose `{ … }` holes each hold one expression, shown as
//! text. `{{` and `}}` write a brace; a lone `}` and an empty `{}` are
//! refused. A hole may hold strings, nested calls and another `$"…"`; a
//! ternary in a hole is written in parentheses.
//!
//! A hole shows a number, a duration, an angle, a flag, a string, an engine
//! value, an entity, or an optional of one of these — `null` when empty. The
//! format is chosen from the hole's type when the script compiles: a
//! `Duration` is a float at run time, and only its type says to show `s`.
//! Arrays, structs and maps are refused.
//!
//! The holes are evaluated left to right, and the text is built in one
//! allocation of the frame arena, whatever the number of holes. A string with
//! no hole is a plain string literal.

mod diagnostics;
mod display;
mod escapes;
mod evaluation;
mod fingerprints;
mod refusals;
mod suspension;

use crate::support::{build, run_text, start};
use khora_script::vm::{Program, Run, Value};
use khora_script::Host;

/// The text the function `name` returns, called with `args`, and the number
/// of objects its run left in the frame arena.
fn text_and_arena(program: &Program, name: &str, args: &[Value]) -> (String, usize) {
    let mut host = Host::new();
    let mut machine = start(program, name, args);
    assert_eq!(machine.run(program, &mut host, u64::MAX), Run::Completed);
    let text = crate::support::shown(&machine, program, &host).expect("it returns a text");
    (text, host.arena.len())
}

/// The text `F` returns, `F` being `fn string F() { <body> }` alongside
/// `declarations`.
fn shown(declarations: &str, body: &str) -> String {
    let source = format!("{declarations}\nfn string F() {{ {body} }}");
    run_text(&build(&source), "F", &[])
}
