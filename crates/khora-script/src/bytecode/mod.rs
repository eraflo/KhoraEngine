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

//! Syntax tree to bytecode, run **after** the type checker and trusting what it
//! proved: `AddInt` or `AddFloat` is picked up front, never at run time.
//!
//! Every statement's start and loop head is a named `Safepoint` ([`sites`]).
//! See the book: concepts/scripting/turns.md, "Stopping is ordinary".
//!
//! A behavior member is a function named `Guard.Damaged`, compiled with the
//! behavior's field table in scope. A field outlives every call, so it is not a
//! register: it compiles to `LoadField`/`StoreField` against the persistent store.

mod behavior;
mod behavior_scope;
mod body;
mod calls;
mod components;
mod events;
pub mod expr;
mod fingerprint;
mod flow;
mod interpolated;
pub mod keys;
mod methods;
mod names;
mod objects;
mod operators;
mod query;
pub mod registers;
pub mod sites;
pub mod stmt;
mod structs;

pub(crate) use structs::constant;

pub use registers::Registers;

use behavior_scope::BehaviorScope;
use body::Body;
use names::Names;

use crate::ast::{BehaviorMember, Item, Module, TypeRef};
use crate::diagnostics::{Diagnostic, Span};
use crate::types::Checked;
use crate::vm::{Function, Instruction, Program, Reg};

/// What a compilation produced.
#[derive(Debug, Clone)]
pub struct Compiled {
    /// The program. Usable only when `diagnostics` holds no errors.
    pub program: Program,
    /// Problems found.
    pub diagnostics: Vec<Diagnostic>,
}

impl Compiled {
    /// Returns whether any diagnostic is an error.
    pub fn has_errors(&self) -> bool {
        crate::diagnostics::has_errors(&self.diagnostics)
    }
}

/// Compiles a type-checked module.
///
/// Passing a module that failed type checking is a caller mistake: the compiler
/// trusts what the checker proved and will emit nonsense rather than diagnose.
pub fn compile(module: &Module) -> Compiled {
    compile_with(module, &crate::native::NativeRegistry::discovered())
}

/// Compiles a module against a specific set of engine functions.
///
/// The resulting program addresses a native **by index**, so it is only valid
/// against a registry built the same way. Pass the same one here and to
/// [`check_with`](crate::types::check_with), and hand the same one to the
/// [`Host`](crate::native::Host) that runs the program — a registry assembled
/// differently would resolve a call to whatever now sits at that slot.
pub fn compile_with(module: &Module, natives: &crate::native::NativeRegistry) -> Compiled {
    // The types `var` declarations inferred: a site records each local's
    // type, and a resumed frame trusts it to tell `int?` from `int`.
    let mut compiler = Compiler::new(crate::types::check_with(module, natives));
    compiler.collect_natives(natives);
    compiler.collect_structs(module);
    compiler.collect_events(module);
    compiler.collect_signatures(module);
    compiler.compile_functions(module);
    fingerprint::seal(&mut compiler.program, natives);
    Compiled {
        program: compiler.program,
        diagnostics: compiler.diagnostics,
    }
}

/// The numeric shape of a value, which is all the compiler needs to pick an
/// instruction.
///
/// Deliberately coarser than [`Ty`](crate::types::Ty): `Duration` and `Angle`
/// are floats here, because once the checker has proved the units agree, the
/// arithmetic is the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// Integer arithmetic.
    Int,
    /// Floating-point arithmetic, including durations and angles.
    Float,
    /// Text. Its own shape because `+` on two strings is not an addition — it
    /// allocates, and the compiler has to know before it picks an instruction.
    Str,
    /// An engine type, by the name a script writes.
    ///
    /// Carried rather than folded into [`Other`](Self::Other) because `v.x` has
    /// to find the accessor that belongs to *this* type — the compiler works in
    /// shapes, so the shape is where the answer has to be.
    Engine(&'static str),
    /// An array: a handle whose binding from a place copies (value
    /// semantics).
    Object,
    /// Not a number: bool, null, a struct, void.
    Other,
}

/// A local variable, and the register holding it.
#[derive(Debug, Clone)]
struct Local {
    name: String,
    register: Reg,
    shape: Shape,
    /// Its type as written, or its shape for one declared with `var`.
    ///
    /// A site records it, so a frame rebuilt in edited code refuses a local
    /// whose type changed.
    ty: String,
    /// The block that declares it, so a local and one it shadows stay apart.
    scope: String,
}

/// Compiler state.
pub struct Compiler {
    /// The program being built.
    pub program: Program,
    /// Problems found.
    pub diagnostics: Vec<Diagnostic>,
    /// What the module's code may name.
    names: Names,
    /// The behavior around the code being compiled.
    scope: BehaviorScope,
    /// The function being compiled.
    body: Body,
    /// What the checker found: the types and the bindings the code follows.
    pub checked: Checked,
    /// Whether a parameter's default is being compiled: an engine
    /// constructor in it is loaded as the value it names.
    pub in_default: bool,
}

impl Compiler {
    fn new(checked: Checked) -> Self {
        Self {
            program: Program::default(),
            diagnostics: Vec::new(),
            names: Names::default(),
            scope: BehaviorScope::default(),
            body: Body::default(),
            checked,
            in_default: false,
        }
    }

    /// Records a problem the compiler cannot work around.
    pub fn error(&mut self, message: impl Into<String>, span: Span) {
        self.diagnostics.push(Diagnostic::error(message, span));
    }

    /// Records a function's index and return shape, refusing a name twice.
    ///
    /// A direct call resolves through [`Names::signatures`], a
    /// dispatch through [`Program::index_of`] (the **first**): one name for two
    /// bodies — `void Update()` beside `on Update()` — would mean two programs.
    /// The first declaration is kept, matching what a dispatch would find.
    fn declare(&mut self, name: String, returns: Shape, index: usize, span: Span) {
        if self.names.signatures.contains_key(&name) {
            self.error(
                format!("`{name}` is declared more than once — rename one of the two"),
                span,
            );
            return;
        }
        self.names.signatures.insert(name.clone(), index);
        self.names.returns.insert(name, returns);
    }

    /// Records the registry's indices, which the emitted code addresses.
    fn collect_natives(&mut self, natives: &crate::native::NativeRegistry) {
        for (index, native) in natives.iter().enumerate() {
            let shape = match native.result {
                crate::native::NativeTy::Int => Shape::Int,
                crate::native::NativeTy::Float
                | crate::native::NativeTy::Duration
                | crate::native::NativeTy::Angle => Shape::Float,
                crate::native::NativeTy::Str => Shape::Str,
                crate::native::NativeTy::Engine(name) => Shape::Engine(name),
                _ => Shape::Other,
            };
            self.names
                .natives
                .insert(native.name.to_owned(), (index, shape));
        }
    }

    /// Assigns an index to every function before compiling any body.
    ///
    /// Walks the items in **the order the bodies will be emitted**, behavior
    /// and state members included: an index counted in any other order names
    /// a different function than the caller meant.
    fn collect_signatures(&mut self, module: &Module) {
        let mut index = 0;
        for item in &module.items {
            match item {
                Item::Function(decl) => {
                    self.declare(
                        decl.name.clone(),
                        shape_of(&decl.return_ty),
                        index,
                        decl.name_span,
                    );
                    index += 1;
                }
                Item::Behavior(decl) | Item::System(decl) => {
                    for member in &decl.members {
                        // A state's members are functions too, counted where
                        // `compile_behavior` emits them.
                        if let BehaviorMember::State(state) = member {
                            for inner in &state.members {
                                let Some((name, returns, span)) =
                                    member_signature(&decl.name, Some(&state.name), inner)
                                else {
                                    continue;
                                };
                                if matches!(inner, BehaviorMember::Method(_)) {
                                    self.names.methods.insert(name.clone());
                                }
                                self.declare(name, returns, index, span);
                                index += 1;
                            }
                            // Then its scheduled bodies, which `compile_state`
                            // emits in the same place.
                            let owner = format!("{}.{}", decl.name, state.name);
                            for (position, name) in sites::timer_names(&owner, &state.members) {
                                self.declare(
                                    name,
                                    Shape::Other,
                                    index,
                                    state.members[position].span(),
                                );
                                index += 1;
                            }
                            continue;
                        }

                        let Some((name, returns, span)) =
                            member_signature(&decl.name, None, member)
                        else {
                            continue;
                        };
                        if matches!(member, BehaviorMember::Method(_)) {
                            self.names.methods.insert(name.clone());
                        }
                        self.declare(name, returns, index, span);
                        index += 1;
                    }

                    // Scheduled bodies are emitted last, so they are counted
                    // last. Named by what each schedule is, they cannot collide
                    // with each other; `declare` still guards them against an
                    // author's own `__every(1)`.
                    for (position, name) in sites::timer_names(&decl.name, &decl.members) {
                        self.declare(name, Shape::Other, index, decl.members[position].span());
                        index += 1;
                    }
                }
                Item::Struct(_) | Item::Component(_) | Item::Event(_) => {}
            }
        }
    }

    fn compile_functions(&mut self, module: &Module) {
        for item in &module.items {
            match item {
                Item::Function(decl) => {
                    self.compile_body(&decl.name, &decl.params, &decl.body);
                }
                Item::Behavior(decl) => self.compile_behavior(decl, false),
                Item::System(decl) => self.compile_behavior(decl, true),
                Item::Struct(_) | Item::Component(_) | Item::Event(_) => {}
            }
        }
    }

    /// Compiles one body into a function of the program.
    fn compile_body(&mut self, name: &str, params: &[crate::ast::Param], body: &crate::ast::Block) {
        self.body.code = Vec::new();
        self.body.locals = Vec::new();
        self.body.registers = Registers::new(params.len());

        // Parameters already own registers `0..n` — that is where the VM's
        // calling convention leaves them — so they are recorded rather than
        // allocated. `Registers::new` reserved the slots.
        for (index, param) in params.iter().enumerate() {
            self.body.locals.push(Local {
                name: param.name.clone(),
                register: index as Reg,
                shape: shape_of(&param.ty),
                ty: keys::type_name(&param.ty),
                scope: "param".to_owned(),
            });
        }

        self.body.naming.reset();
        self.body.row_writes.clear();
        self.record_entry();
        self.compile_statements(&body.statements);
        if self.body.registers.overflowed() {
            self.error(
                format!(
                    "`{name}` needs more than {} registers — split it into smaller functions",
                    Reg::MAX as usize + 1
                ),
                body.span,
            );
        }

        // A function that falls off its end returns nothing. The VM handles
        // that, but emitting it makes the intent explicit in a disassembly.
        let unit = self.body.registers.temp();
        self.emit(Instruction::LoadConst {
            dst: unit,
            value: crate::vm::Value::Unit,
        });
        self.emit(Instruction::Return { src: unit });

        let code = std::mem::take(&mut self.body.code);
        let mut sites = std::mem::take(&mut self.body.naming.sites);
        // Recorded in emission order already; sorted for a reader that looks a
        // counter up, stably so the first site at a counter stays first.
        sites.sort_by_key(|site| site.pc);
        self.program.functions.push(Function {
            name: name.to_owned(),
            arity: params.len(),
            registers: self.body.registers.frame_size(),
            code,
            fingerprint: 0,
            sites,
        });
    }

    /// Appends an instruction, returning its index.
    pub fn emit(&mut self, instruction: Instruction) -> usize {
        self.body.code.push(instruction);
        self.body.code.len() - 1
    }

    /// Returns the index the next instruction will take, a jump target.
    pub fn here(&self) -> usize {
        self.body.code.len()
    }

    /// Points a previously emitted jump at the current position.
    ///
    /// Forward jumps are emitted before their destination is known, so the
    /// placeholder is patched once the target exists.
    pub fn patch_to_here(&mut self, index: usize) {
        let target = self.here();
        self.patch(index, target);
    }

    /// Points a previously emitted jump at `target`.
    pub fn patch(&mut self, index: usize, target: usize) {
        match self.body.code.get_mut(index) {
            Some(Instruction::Jump { target: slot })
            | Some(Instruction::JumpIfNot { target: slot, .. })
            | Some(Instruction::JumpIfNull { target: slot, .. }) => *slot = target,
            // Only jumps are ever patched; anything else is a compiler bug, and
            // silently corrupting an unrelated instruction would be worse than
            // leaving it alone.
            _ => {}
        }
    }

    // ── Scopes and locals ─────────────────────────────

    /// Opens a scope, returning the mark to close it with.
    pub fn open_scope(&mut self) -> (usize, usize) {
        (self.body.locals.len(), self.body.registers.scope_mark())
    }

    /// Closes a scope, dropping the locals declared inside it.
    pub fn close_scope(&mut self, mark: (usize, usize)) {
        self.body.locals.truncate(mark.0);
        self.body.registers.close_scope(mark.1);
    }

    /// Declares a local of type `ty` (as written) and returns its register.
    pub fn declare_local(&mut self, name: &str, shape: Shape, ty: String) -> Reg {
        let register = self.body.registers.local();
        let scope = self.body.naming.scope();
        self.body.locals.push(Local {
            name: name.to_owned(),
            register,
            shape,
            ty,
            scope,
        });
        register
    }

    /// Hides every local now in scope from lookup, returning what to restore
    /// with [`reveal_locals`](Self::reveal_locals).
    pub fn hide_locals(&mut self) -> usize {
        std::mem::replace(&mut self.body.hidden_locals, self.body.locals.len())
    }

    /// Undoes [`hide_locals`](Self::hide_locals).
    pub fn reveal_locals(&mut self, hidden: usize) {
        self.body.hidden_locals = hidden;
    }

    /// Names a register already holding a value as a local, until the scope
    /// that holds it closes.
    pub fn bind_local(&mut self, name: &str, register: Reg, shape: Shape, ty: String) {
        let scope = self.body.naming.scope();
        self.body.locals.push(Local {
            name: name.to_owned(),
            register,
            shape,
            ty,
            scope,
        });
    }

    /// Finds a local, innermost first so an inner declaration shadows an outer.
    pub fn lookup_local(&self, name: &str) -> Option<(Reg, Shape)> {
        self.body.locals[self.body.hidden_locals.min(self.body.locals.len())..]
            .iter()
            .rev()
            .find(|local| local.name == name)
            .map(|local| (local.register, local.shape))
    }
}

/// Returns the numeric shape a written type compiles to.
pub fn shape_of(ty: &TypeRef) -> Shape {
    match ty {
        // An optional holds its type's values or `null`, and only a value
        // ever reaches an instruction that cares — the checker refuses
        // arithmetic on an optional until it is unwrapped.
        TypeRef::Optional { inner, .. } => shape_of(inner),
        TypeRef::Array { .. } => Shape::Object,
        TypeRef::Named { name, .. } => match name.as_str() {
            "int" => Shape::Int,
            // Durations and angles are floats at run time: the checker has
            // already proved the units agree, so the arithmetic is the same.
            "float" | "Duration" | "Angle" => Shape::Float,
            "string" => Shape::Str,
            "bool" | "Entity" => Shape::Other,
            asset if khora_core::asset::AssetKind::from_ergon_name(asset).is_some() => Shape::Other,
            // Borrowed from the checker's list so the name is `'static`, which
            // is what lets a shape carry it. Any other name the checker let
            // through is a struct.
            other => crate::types::ty::ENGINE_TYPES
                .iter()
                .find(|known| **known == other)
                .map_or(Shape::Object, |known| Shape::Engine(known)),
        },
        _ => Shape::Other,
    }
}

/// Returns the numeric shape of a state slot: a parameter's or a field's declared type.
///
/// Looked up by name rather than tracked alongside, because the slot list is
/// what the layout records and the layout is what a reload compares. Two
/// parallel lists would be two things to keep in step.
fn shape_of_state_slot(decl: &crate::ast::StateDecl, slot: &str) -> Shape {
    if let Some(param) = decl.params.iter().find(|param| param.name == slot) {
        return shape_of(&param.ty);
    }
    for member in &decl.members {
        if let BehaviorMember::Field(field) = member {
            if field.name == slot {
                return shape_of(&field.ty);
            }
        }
    }
    Shape::Other
}

/// Returns the compiled name, return shape and source span of a behavior member.
///
/// The name comes from [`dispatch`](crate::dispatch), where its reader lives:
/// a handler compiled under another spelling would never fire. The span is the
/// *name*, what a duplicate report points at.
fn member_signature(
    behavior: &str,
    state: Option<&str>,
    member: &BehaviorMember,
) -> Option<(String, Shape, Span)> {
    let qualify = |name: &str| match state {
        Some(state) => crate::dispatch::state_handler_name(behavior, state, name),
        None => crate::dispatch::handler_name(behavior, name),
    };

    match member {
        BehaviorMember::Method(method) => Some((
            qualify(&method.name),
            shape_of(&method.return_ty),
            method.name_span,
        )),
        BehaviorMember::Handler(handler) => {
            Some((qualify(&handler.event), Shape::Other, handler.event_span))
        }
        _ => None,
    }
}

/// Returns the parameters and body of a member that compiles to a function.
///
/// Answers `Some` for exactly the members [`member_signature`] names: an index
/// counted for a body never emitted would shift every function after it.
fn member_body(member: &BehaviorMember) -> Option<(&[crate::ast::Param], &crate::ast::Block)> {
    match member {
        BehaviorMember::Method(method) => Some((&method.params, &method.body)),
        BehaviorMember::Handler(handler) => Some((&handler.params, &handler.body)),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
