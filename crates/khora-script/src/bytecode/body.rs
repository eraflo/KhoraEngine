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

//! The function being compiled.

use super::flow::LoopContext;
use super::query::RowWrites;
use super::sites::Naming;
use super::{Local, Registers};
use crate::vm::Instruction;

/// The instructions of the function being compiled, and where the compiler is in it.
#[derive(Default)]
pub(super) struct Body {
    /// Instructions of the function being compiled.
    pub(super) code: Vec<Instruction>,
    /// Register allocation for the current function.
    pub(super) registers: Registers,
    /// Locals in scope, innermost last.
    pub(super) locals: Vec<Local>,
    /// How many of [`locals`](Self::locals) a name may not resolve to.
    ///
    /// While an entered state's defaults compile, the locals of the member
    /// the `become` is written in are still live and recorded at its sites,
    /// but not the state's to read.
    pub(super) hidden_locals: usize,
    /// The sites of the function being compiled, and where the compiler is.
    pub(super) naming: Naming,
    /// The loops around the code being compiled, innermost last — what a
    /// `break` or `continue` acts on.
    pub(super) loops: Vec<LoopContext>,
    /// The sweeps around the code being compiled, innermost last — what ends
    /// a row when the body leaves it.
    pub(super) row_writes: Vec<RowWrites>,
}
