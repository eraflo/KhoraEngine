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

//! Operations on an entity: its natives called as methods, and the component
//! writes `Set`, `Add`, `Remove`, `Spawn`.
//!
//! `e.SetPosition(v)` is a `NativeCall` like any engine function, the receiver
//! in the first argument register. A component write evaluates the receiver,
//! then each field in the order written, into consecutive registers, and one
//! instruction queues the command — no stop in between.

use super::{Compiler, Shape};
use crate::ast::Expr;
use crate::types::Ty;
use crate::vm::{Instruction, Patch, Reg, SpawnPlan, Value, WriteMode};

/// A component literal's parts: its name and its written fields.
type Literal<'e> = (&'e str, &'e [(String, crate::diagnostics::Span, Expr)]);

impl Compiler {
    /// Compiles `object.name(args)` when `object` is an entity, or returns `None`.
    pub(super) fn compile_entity_method(
        &mut self,
        object: &Expr,
        name: &str,
        args: &[Expr],
        binding: Option<&[crate::types::Bound]>,
        span: crate::diagnostics::Span,
    ) -> Option<(Reg, Shape)> {
        if self.type_of(object) != Some(&Ty::Entity) {
            return None;
        }
        match name {
            "Set" | "Add" => {
                let mode = if name == "Set" {
                    WriteMode::Set
                } else {
                    WriteMode::Add
                };
                let Some(literal) = args.first().and_then(literal) else {
                    self.error(format!("`{name}` takes a component literal"), span);
                    return Some(self.constant(Value::Unit, Shape::Other));
                };
                Some(self.compile_write(mode, object, literal))
            }
            "Remove" => {
                let Some(Expr::Ident {
                    name: component, ..
                }) = args.first()
                else {
                    self.error("`Remove` takes a component's name", span);
                    return Some(self.constant(Value::Unit, Shape::Other));
                };
                Some(self.compile_remove(object, component))
            }
            "Raise" => Some(self.compile_raise(object, args, span)),
            "SetMaterial" => {
                let Some(material) = args.first() else {
                    self.error("`SetMaterial` takes the material", span);
                    return Some(self.constant(Value::Unit, Shape::Other));
                };
                Some(self.compile_set_material(object, material))
            }
            "Get" | "Has" => {
                let Some(Expr::Ident {
                    name: component, ..
                }) = args.first()
                else {
                    self.error(format!("`{name}` takes a component's name"), span);
                    return Some(self.constant(Value::Unit, Shape::Other));
                };
                Some(self.compile_read(name == "Get", object, component))
            }
            _ => {
                let (index, _) = self.names.natives.get(name).copied()?;
                let target = super::calls::CallTarget::Native(index);
                if let Some(binding) = binding {
                    return Some(self.emit_bound_call(target, name, Some(object), args, binding));
                }
                let all: Vec<&Expr> = std::iter::once(object).chain(args).collect();
                Some(self.emit_call(target, name, &all))
            }
        }
    }

    /// Compiles `Spawn(position, C1 { … }, …)`, or the stamp form when the first
    /// argument is a stamp.
    pub(super) fn compile_spawn(
        &mut self,
        args: &[Expr],
        labels: &[Option<crate::ast::Label>],
        span: crate::diagnostics::Span,
    ) -> (Reg, Shape) {
        if args
            .first()
            .and_then(|first| self.type_of(first))
            .is_some_and(crate::types::stamp_spawn::is_stamp)
        {
            return self.compile_stamp_spawn(args, labels, span);
        }
        let Some((position, components)) = args.split_first() else {
            self.error("`Spawn` takes a position", span);
            return self.constant(Value::Unit, Shape::Other);
        };
        let literals: Option<Vec<Literal<'_>>> = components.iter().map(literal).collect();
        let Some(literals) = literals else {
            self.error("`Spawn` takes component literals after its position", span);
            return self.constant(Value::Unit, Shape::Other);
        };

        // The new entity, named at once: below the mark, it outlives the
        // spawn's own registers.
        let dst = self.body.registers.temp();
        let mark = self.body.registers.mark();
        let at = self.body.registers.temp();
        self.place(position, at);
        let count: usize = literals.iter().map(|(_, fields)| fields.len()).sum();
        let base =
            self.compile_fields(literals.iter().flat_map(|&(component, fields)| {
                fields.iter().map(move |field| (component, field))
            }));
        let patches = literals
            .iter()
            .map(|&(component, fields)| self.component_patch(component, fields))
            .collect();
        let spawn = self.push_spawn(patches, None);
        self.emit(Instruction::SpawnEntity {
            dst,
            position: at,
            spawn,
            base,
            count: count as u16,
        });
        self.body.registers.release_to(mark);
        (dst, Shape::Other)
    }

    /// Compiles `Spawn(stamp, C1 { … }, …, at: position, facing: rotation)`.
    ///
    /// Every argument is evaluated in the order written, each into the register
    /// the instruction reads it from; a missing `facing:` is `null`, the
    /// stamp's own turn.
    fn compile_stamp_spawn(
        &mut self,
        args: &[Expr],
        labels: &[Option<crate::ast::Label>],
        span: crate::diagnostics::Span,
    ) -> (Reg, Shape) {
        let label = |at: usize| {
            labels
                .get(at)
                .and_then(Option::as_ref)
                .map(|label| label.name.as_str())
        };
        let Some(stamp) = args.first() else {
            self.error("`Spawn` of a stamp needs its stamp", span);
            return self.constant(Value::Unit, Shape::Other);
        };
        let mut literals: Vec<Literal<'_>> = Vec::new();
        for (at, argument) in args.iter().enumerate().skip(1) {
            if label(at).is_some() {
                continue;
            }
            let Some(component) = literal(argument) else {
                self.error("`Spawn` takes component literals after its stamp", span);
                return self.constant(Value::Unit, Shape::Other);
            };
            literals.push(component);
        }
        if !(1..args.len()).any(|at| label(at) == Some("at")) {
            self.error("`Spawn` of a stamp needs `at:`", span);
            return self.constant(Value::Unit, Shape::Other);
        }

        // The imprint's root, named at once: below the mark, it outlives the
        // spawn's own registers.
        let dst = self.body.registers.temp();
        let mark = self.body.registers.mark();
        let held = self.body.registers.temp();
        let position = self.body.registers.temp();
        let facing = self.body.registers.temp();
        let count: usize = literals.iter().map(|(_, fields)| fields.len()).sum();
        let base = self.body.registers.temp();
        let slots: Vec<Reg> = std::iter::once(base)
            .chain((1..count).map(|_| self.body.registers.temp()))
            .collect();

        self.place(stamp, held);
        let mut fields = slots.into_iter();
        let mut turned = false;
        let mut components = literals.iter();
        for (at, argument) in args.iter().enumerate().skip(1) {
            match label(at) {
                Some("at") => self.place(argument, position),
                Some("facing") => {
                    self.place(argument, facing);
                    turned = true;
                }
                Some(_) => {}
                None => {
                    let Some(&(component, written)) = components.next() else {
                        continue;
                    };
                    for field in written {
                        if let Some(slot) = fields.next() {
                            self.compile_literal_field(component, field, slot);
                        }
                    }
                }
            }
        }
        if !turned {
            self.emit(Instruction::LoadConst {
                dst: facing,
                value: Value::Null,
            });
        }

        let patches = literals
            .iter()
            .map(|&(component, fields)| self.component_patch(component, fields))
            .collect();
        let named = match stamp {
            Expr::Ident { name, .. } => Some(format!("`{name}`")),
            _ => None,
        };
        let spawn = self.push_spawn(patches, named);
        self.emit(Instruction::SpawnStamp {
            dst,
            stamp: held,
            position,
            facing,
            spawn,
            base,
            count: count as u16,
        });
        self.body.registers.release_to(mark);
        (dst, Shape::Other)
    }

    /// Records a spawn's patches — and what a fault calls its stamp — and
    /// returns its index.
    fn push_spawn(&mut self, patches: Vec<u32>, stamp: Option<String>) -> u32 {
        self.program.spawns.push(SpawnPlan { patches, stamp });
        (self.program.spawns.len() - 1) as u32
    }

    /// Compiles `entity.Set(C { … })` and `entity.Add(C { … })`.
    fn compile_write(
        &mut self,
        mode: WriteMode,
        object: &Expr,
        literal: Literal<'_>,
    ) -> (Reg, Shape) {
        let (component, fields) = literal;
        let mark = self.body.registers.mark();
        let entity = self.body.registers.temp();
        self.place(object, entity);
        let base = self.compile_fields(fields.iter().map(|field| (component, field)));
        let patch = self.component_patch(component, fields);
        self.emit(Instruction::WriteComponent {
            mode,
            entity,
            patch,
            base,
            count: fields.len() as u16,
        });
        self.body.registers.release_to(mark);
        self.constant(Value::Unit, Shape::Other)
    }

    /// Compiles `entity.Get(C)` and `entity.Has(C)`; the component joins the
    /// program's read set, which decides what the frame projects.
    fn compile_read(&mut self, copy: bool, object: &Expr, component: &str) -> (Reg, Shape) {
        self.record_read(component);
        let mark = self.body.registers.mark();
        let entity = self.body.registers.temp();
        self.place(object, entity);
        let name = self.intern(component);
        self.body.registers.release_to(mark);
        let dst = self.body.registers.temp();
        if copy {
            let count = self
                .names
                .component_decls
                .get(component)
                .map_or(0, |decl| decl.fields.len());
            self.emit(Instruction::GetComponent {
                dst,
                entity,
                component: name,
                count: count as u16,
            });
            (dst, Shape::Object)
        } else {
            self.emit(Instruction::HasComponent {
                dst,
                entity,
                component: name,
            });
            (dst, Shape::Other)
        }
    }

    /// Adds `component` to the program's read set, sorted, each once.
    pub(super) fn record_read(&mut self, component: &str) {
        if let Err(at) = self
            .program
            .reads
            .binary_search_by(|known| known.as_str().cmp(component))
        {
            self.program.reads.insert(at, component.to_owned());
        }
    }

    /// Compiles `entity.SetMaterial(m)`.
    fn compile_set_material(&mut self, object: &Expr, material: &Expr) -> (Reg, Shape) {
        let mark = self.body.registers.mark();
        let entity = self.body.registers.temp();
        self.place(object, entity);
        let held = self.body.registers.temp();
        self.place(material, held);
        let what = match material {
            Expr::Ident { name, .. } => format!("`{name}`"),
            _ => "the material".to_owned(),
        };
        let what = self.intern(&what);
        self.emit(Instruction::SetMaterial {
            entity,
            material: held,
            what,
        });
        self.body.registers.release_to(mark);
        self.constant(Value::Unit, Shape::Other)
    }

    fn compile_remove(&mut self, object: &Expr, component: &str) -> (Reg, Shape) {
        let mark = self.body.registers.mark();
        let entity = self.body.registers.temp();
        self.place(object, entity);
        let component = self.intern(component);
        self.emit(Instruction::RemoveComponent { entity, component });
        self.body.registers.release_to(mark);
        self.constant(Value::Unit, Shape::Other)
    }

    /// Compiles `target.Raise(E(args))`: the payload in consecutive registers, an
    /// `int` given where the event says `float` arriving as that float.
    fn compile_raise(
        &mut self,
        object: &Expr,
        args: &[Expr],
        span: crate::diagnostics::Span,
    ) -> (Reg, Shape) {
        let Some(call @ Expr::Call { callee, args, .. }) = args.first() else {
            self.error("`Raise` takes an event", span);
            return self.constant(Value::Unit, Shape::Other);
        };
        let binding = self.binding_of(std::ptr::from_ref(call) as usize);
        let Expr::Ident { name: event, .. } = callee.as_ref() else {
            self.error("`Raise` takes an event", span);
            return self.constant(Value::Unit, Shape::Other);
        };
        let declared = self
            .names
            .event_shapes
            .get(event)
            .cloned()
            .unwrap_or_default();
        let mark = self.body.registers.mark();
        let entity = self.body.registers.temp();
        self.place(object, entity);
        if let Some(binding) = binding {
            // Named: evaluated as written, carried in declaration order.
            let floats: Vec<bool> = declared
                .iter()
                .map(|shape| *shape == Shape::Float)
                .collect();
            let (base, argc) = self.place_bound(None, args, &binding, &floats);
            let event = self.intern(event);
            self.emit(Instruction::Raise {
                entity,
                event,
                base,
                argc,
            });
            self.body.registers.release_to(mark);
            return self.constant(Value::Unit, Shape::Other);
        }
        let base = self.body.registers.temp();
        let slots: Vec<Reg> = std::iter::once(base)
            .chain((1..args.len()).map(|_| self.body.registers.temp()))
            .collect();
        for (index, (value, slot)) in args.iter().zip(slots).enumerate() {
            let inner = self.body.registers.mark();
            let (register, shape) = self.compile_value(value);
            if shape == Shape::Int && declared.get(index) == Some(&Shape::Float) {
                self.emit(Instruction::IntToFloat {
                    dst: slot,
                    src: register,
                });
            } else if register != slot {
                self.emit(Instruction::Move {
                    dst: slot,
                    src: register,
                });
            }
            self.body.registers.release_to(inner);
        }
        let event = self.intern(event);
        self.emit(Instruction::Raise {
            entity,
            event,
            base,
            argc: args.len() as u8,
        });
        self.body.registers.release_to(mark);
        self.constant(Value::Unit, Shape::Other)
    }

    /// Places the fields' values, as written, in consecutive registers; returns the first.
    ///
    /// Every slot is reserved before any value compiles, so a value's own
    /// temporaries cannot land between two of them. An `int` written to a
    /// `float` field arrives as the float it means.
    fn compile_fields<'e>(
        &mut self,
        fields: impl Iterator<Item = (&'e str, &'e (String, crate::diagnostics::Span, Expr))> + Clone,
    ) -> Reg {
        let count = fields.clone().count();
        let base = self.body.registers.temp();
        let slots: Vec<Reg> = std::iter::once(base)
            .chain((1..count).map(|_| self.body.registers.temp()))
            .collect();
        for ((component, field), slot) in fields.zip(slots) {
            self.compile_literal_field(component, field, slot);
        }
        base
    }

    /// Compiles one field of a component literal into `slot`, an `int` given where
    /// the component declares a `float` arriving as that float.
    fn compile_literal_field(
        &mut self,
        component: &str,
        (field, _, value): &(String, crate::diagnostics::Span, Expr),
        slot: Reg,
    ) {
        let inner = self.body.registers.mark();
        let (register, shape) = self.compile_value(value);
        let declared = self
            .names
            .component_decls
            .get(component)
            .and_then(|decl| decl.fields.iter().find(|known| known.name == *field))
            .map(|known| super::shape_of(&known.ty));
        if shape == Shape::Int && declared == Some(Shape::Float) {
            self.emit(Instruction::IntToFloat {
                dst: slot,
                src: register,
            });
        } else if register != slot {
            self.emit(Instruction::Move {
                dst: slot,
                src: register,
            });
        }
        self.body.registers.release_to(inner);
    }

    /// Compiles `expr`, evaluated into `slot`.
    fn place(&mut self, expr: &Expr, slot: Reg) {
        let inner = self.body.registers.mark();
        let (register, _) = self.compile_expr(expr);
        if register != slot {
            self.emit(Instruction::Move {
                dst: slot,
                src: register,
            });
        }
        self.body.registers.release_to(inner);
    }

    /// Returns the patch of `component` writing `fields`, shared with every write of
    /// the same fields in the same order.
    fn component_patch(
        &mut self,
        component: &str,
        fields: &[(String, crate::diagnostics::Span, Expr)],
    ) -> u32 {
        let patch = Patch {
            component: component.to_owned(),
            fields: fields.iter().map(|(name, _, _)| name.clone()).collect(),
        };
        let index = match self
            .program
            .patches
            .iter()
            .position(|known| *known == patch)
        {
            Some(index) => index,
            None => {
                self.program.patches.push(patch);
                self.program.patches.len() - 1
            }
        };
        index as u32
    }

    /// Returns the index of `text` among the program's strings, deduplicated: the
    /// same text written in twenty places is one entry.
    pub(super) fn intern(&mut self, text: &str) -> u32 {
        let index = match self.program.strings.iter().position(|known| known == text) {
            Some(index) => index,
            None => {
                self.program.strings.push(text.to_owned());
                self.program.strings.len() - 1
            }
        };
        index as u32
    }
}

/// Returns a component literal's name and fields, when `expr` is one.
fn literal(expr: &Expr) -> Option<Literal<'_>> {
    match expr {
        Expr::StructLit { name, fields, .. } => Some((name.as_str(), fields.as_slice())),
        _ => None,
    }
}
