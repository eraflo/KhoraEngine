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

//! What a module's code may name, gathered before any body is compiled.

use std::collections::{HashMap, HashSet};

use super::Shape;
use crate::ast::StructDecl;

/// The functions, types and events a program declares or calls, each by name.
#[derive(Default)]
pub(super) struct Names {
    /// Function name to index, resolved before any body is compiled so a call
    /// forward is as cheap as a call back.
    pub(super) signatures: HashMap<String, usize>,
    /// Return shape per function, to pick the right comparison at a call site.
    pub(super) returns: HashMap<String, Shape>,
    /// The compiled names of a behavior's or a state's *methods*: what a bare call may name.
    ///
    /// A handler compiles to the same form of name (`Guard.Hit` for `on Hit`)
    /// and is never called by name.
    pub(super) methods: HashSet<String>,
    /// Engine function name to its index in the registry, and its result shape.
    pub(super) natives: HashMap<String, (usize, Shape)>,
    /// The structs the module declares, by name — what a literal fills its
    /// fields from.
    pub(super) struct_decls: HashMap<String, StructDecl>,
    /// The components the program writes, by name — what a write's field is
    /// declared as.
    pub(super) component_decls: HashMap<String, StructDecl>,
    /// The events in scope, by name: each parameter's shape — what a raise's
    /// `int` argument is widened to.
    pub(super) event_shapes: HashMap<String, Vec<Shape>>,
}
