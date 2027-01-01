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

//! # Ergon — the Khora scripting language
//!
//! Ergon exists for one reason no off-the-shelf language satisfies: the engine's
//! [`Agent`] contract requires a subsystem to *degrade on demand*. The DCC hands
//! out a frame budget, and whatever consumes it must be able to stop partway,
//! hand back control, and continue next frame having lost nothing. Lua, Rhai and
//! WASM run to completion or they fail; none of them takes orders from an
//! external scheduler.
//!
//! So the virtual machine is **interruptible by construction**. That single
//! property pays for two separate features, and leaves room for a third:
//!
//! | Reason to suspend | Resumes |
//! |---|---|
//! | Out of fuel (the GORNA budget) | as soon as the budget allows |
//! | `await <duration>` | when it elapses |
//!
//! Awaiting an event would be the same suspension with another reason; it is
//! not in the language yet, and `await` takes only a duration. Declarative
//! time (`every 0.5s`) and `async/await` are not separate systems bolted on —
//! they are the budget mechanism wearing a different hat.
//!
//! ## The chain
//!
//! Lexer, parser, type checker, bytecode compiler and VM. A program stopped and
//! resumed gives the same result as one run straight through.
//!
//! [`Agent`]: khora_core::agent::Agent

#![warn(missing_docs)]

// `#[ergon_fn]` writes `::khora_script::…` paths, which have to resolve inside
// this crate too — the built-ins are declared with the same macro a game uses,
// so the macro is exercised by the language's own code rather than only by its
// consumers.
extern crate self as khora_script;

pub mod arena;
pub mod ast;
pub mod bridge;
pub mod bytecode;
pub mod diagnostics;
pub mod dispatch;
pub mod lexer;
pub mod lifecycle;
pub mod modules;
pub mod native;
pub mod parser;
pub mod pipeline;
pub mod reload;
pub mod source_map;
pub mod toolchain;
pub mod types;
pub mod vm;

// Re-exported for `#[ergon_fn]`, whose expansion submits through it. A crate
// exposing a function to Ergon should need `khora-script` and nothing else;
// without this it would have to declare `inventory` too, for a reason visible
// only in a macro's output.
pub use inventory;

pub use arena::{Arena, ArenaRef, Object, PersistentStore};
pub use ast::{BehaviorDecl, Expr, Item, Module, Stmt, TypeRef};
pub use bytecode::{compile, Compiled};
pub use diagnostics::{Diagnostic, Severity, SourceFile, Span};
pub use dispatch::{deliver, handles, NotDelivered};
pub use khora_macros::ergon_fn;
pub use lexer::{lex, Keyword, Lexed, Token, TokenKind};
pub use modules::{resolve, MemoryLoader, Resolved, SourceLoader};
pub use native::{
    Host, NativeContext, NativeError, NativeFn, NativeRegistry, NativeTy, ScriptType,
};
pub use parser::{parse, Parsed};
pub use pipeline::{compile_module, CompileOutcome};
pub use source_map::{Location, SourceMap};
pub use types::{check, Checked, Ty};
pub use vm::{Function, Instruction, Machine, Program, Run, Suspension, Value};

/// The module the engine serves its component declarations from.
///
/// `import "engine/components.erg";` — it mirrors the components the engine
/// stores, and is exempt from the rules on a script's own `component`.
pub const ENGINE_COMPONENTS_MODULE: &str = "engine/components.erg";

/// The module the engine serves its events from — `Touched`, `Separated`.
///
/// Served whatever the loader, and in scope in every module without an
/// import: a script handles what the engine raises without declaring it.
pub const ENGINE_EVENTS_MODULE: &str = "engine/events.erg";

/// The modules the engine serves from memory, never read from a file.
///
/// An import of one names no file of the project: no asset depends on it.
pub const ENGINE_MODULES: [&str; 2] = [ENGINE_COMPONENTS_MODULE, ENGINE_EVENTS_MODULE];

/// Returns the source of [`ENGINE_EVENTS_MODULE`]: one `event` per event the
/// engine raises ([`ENGINE_EVENTS`](khora_core::script::ENGINE_EVENTS)).
pub(crate) fn engine_events_source() -> String {
    let mut source = String::from(
        "// The events the engine raises. Served by the engine, never written to disk.\n",
    );
    for event in khora_core::script::ENGINE_EVENTS {
        let params: Vec<String> = event
            .params
            .iter()
            .map(|(ty, name)| format!("{ty} {name}"))
            .collect();
        source.push_str(&format!("event {}({});\n", event.name, params.join(", ")));
    }
    source
}

#[cfg(test)]
mod tests;
