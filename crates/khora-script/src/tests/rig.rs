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

//! What the unit tests of several modules share: compiling a source, reading
//! what the checker refuses in it, and running it.

use crate::ast::Module;
use crate::bytecode::compile_with;
use crate::diagnostics::Diagnostic;
use crate::lexer::lex;
use crate::native::{Host, NativeRegistry};
use crate::parser::parse;
use crate::types::check_with;
use crate::vm::{Machine, Program, Run, Value};

/// Returns the program of `source`, every stage having nothing to say, with
/// the engine's own natives.
pub(crate) fn build(source: &str) -> Program {
    build_with(source, &NativeRegistry::discovered())
}

/// Returns the program of `source`, every stage having nothing to say, with
/// `natives`.
pub(crate) fn build_with(source: &str, natives: &NativeRegistry) -> Program {
    let module = parsed(source);
    let checked = check_with(&module, natives).diagnostics;
    assert!(checked.is_empty(), "should check:\n{source}\n{checked:?}");
    let compiled = compile_with(&module, natives);
    let said = compiled.diagnostics;
    assert!(said.is_empty(), "should compile:\n{source}\n{said:?}");
    compiled.program
}

/// Returns what the checker says of `source`, which must parse.
pub(crate) fn checked(source: &str) -> Vec<Diagnostic> {
    check_with(&parsed(source), &NativeRegistry::discovered()).diagnostics
}

/// Returns the messages of [`checked`].
pub(crate) fn check_errors(source: &str) -> Vec<String> {
    check_errors_with(source, &NativeRegistry::discovered())
}

/// Returns the messages of the checker about `source`, with `natives`.
pub(crate) fn check_errors_with(source: &str, natives: &NativeRegistry) -> Vec<String> {
    let found = check_with(&parsed(source), natives).diagnostics;
    found.into_iter().map(|d| d.message).collect()
}

/// Returns what `function` of `source` gives, run to its end.
pub(crate) fn result_of(source: &str, function: &str) -> Value {
    let program = build(source);
    let mut machine = Machine::new(&program, function, &[]).expect("the function exists");
    let run = machine.run(&program, &mut Host::new(), 1_000_000);
    assert_eq!(run, Run::Completed, "`{function}` of:\n{source}");
    machine.result()
}

/// Returns the syntax tree of `source`, read with nothing to say.
fn parsed(source: &str) -> Module {
    let lexed = lex(source);
    let said = lexed.diagnostics;
    assert!(said.is_empty(), "should lex:\n{source}\n{said:?}");
    let parsed = parse(lexed.tokens);
    let said = parsed.diagnostics;
    assert!(said.is_empty(), "should parse:\n{source}\n{said:?}");
    parsed.module
}
