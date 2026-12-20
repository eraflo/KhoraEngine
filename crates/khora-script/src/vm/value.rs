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

//! Runtime values: small enough to copy cheaply into a register file frozen on every suspension.
//!
//! The checker has already proved the program well-typed, so `Duration` and
//! `Angle` are plain floats here.

use khora_core::ecs::entity::EntityId;
use serde::{Deserialize, Serialize};

use crate::arena::{Arena, ArenaRef, Object};

/// A runtime value.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Value {
    /// The absence of a value: an unset register, or `void`.
    Unit,
    /// 64-bit signed integer.
    Int(i64),
    /// 32-bit float. Also carries `Duration` (seconds) and `Angle` (radians).
    Float(f32),
    /// Boolean.
    Bool(bool),
    /// An ECS entity handle.
    ///
    /// Carried inline rather than through the arena because it is two `u32`s
    /// and a register already holds more than that — and because an entity
    /// outlives the frame that named it, which the arena's contents do not.
    Entity(EntityId),
    /// An asset reference: its identity, kind and form.
    ///
    /// Inline like [`Entity`](Self::Entity): twenty bytes, which a register
    /// holds without growing.
    Asset(khora_core::script::ScriptAsset),
    /// Text, wherever it lives.
    Str(StrRef),
    /// A 2D vector.
    Vec2(khora_core::math::Vec2),
    /// A position, direction or scale.
    ///
    /// Inline like [`Entity`](Self::Entity) rather than through the arena:
    /// gameplay computes vectors constantly, and an arena allocation per
    /// intermediate would make the commonest arithmetic in a game the most
    /// expensive thing in the frame.
    Vec3(khora_core::math::Vec3),
    /// A 4D vector.
    Vec4(khora_core::math::Vec4),
    /// A rotation.
    Quat(khora_core::math::Quaternion),
    /// A linear colour.
    ///
    /// These five widen a register to sixteen bytes plus the tag: the price of
    /// [`script_value_table`](khora_core::script_value_table) covering every
    /// engine type at once.
    Color(khora_core::math::LinearRgba),
    /// Absent optional.
    Null,
    /// An array, wherever it lives.
    Obj(ObjRef),
}

impl Value {
    /// Returns the integer inside, or `None`.
    pub fn as_int(self) -> Option<i64> {
        match self {
            Self::Int(n) => Some(n),
            _ => None,
        }
    }

    /// Returns the float inside, widening an integer.
    ///
    /// The widening matches the one implicit conversion the language allows, so
    /// the compiler does not have to emit a conversion for every literal used
    /// in a float context.
    pub fn as_float(self) -> Option<f32> {
        match self {
            Self::Float(x) => Some(x),
            Self::Int(n) => Some(n as f32),
            _ => None,
        }
    }

    /// Returns the boolean inside, or `None`.
    pub fn as_bool(self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(b),
            _ => None,
        }
    }

    /// Returns the entity inside, or `None`.
    pub fn as_entity(self) -> Option<EntityId> {
        match self {
            Self::Entity(id) => Some(id),
            _ => None,
        }
    }

    /// Returns the 3D vector inside, or `None`.
    pub fn as_vec3(self) -> Option<khora_core::math::Vec3> {
        match self {
            Self::Vec3(v) => Some(v),
            _ => None,
        }
    }

    /// Returns the string reference inside, or `None`.
    ///
    /// A *reference*, not the text: resolving it needs the program and the
    /// arena, which a value on its own does not carry.
    pub fn as_str_ref(self) -> Option<StrRef> {
        match self {
            Self::Str(reference) => Some(reference),
            _ => None,
        }
    }

    /// Returns the object reference inside, or `None`.
    pub(crate) fn as_obj(self) -> Option<ObjRef> {
        match self {
            Self::Obj(reference) => Some(reference),
            _ => None,
        }
    }

    /// Returns whether this is text or an object — a value whose content lives
    /// somewhere else and has to be carried out of a frame by value.
    pub(crate) fn is_reference(self) -> bool {
        matches!(self, Self::Str(_) | Self::Obj(_))
    }

    /// Returns whether this is the absent optional.
    pub fn is_null(self) -> bool {
        matches!(self, Self::Null)
    }

    /// Returns the short type name, for fault messages.
    pub fn type_name(self) -> &'static str {
        match self {
            Self::Unit => "void",
            Self::Int(_) => "int",
            Self::Float(_) => "float",
            Self::Bool(_) => "bool",
            Self::Entity(_) => "Entity",
            Self::Asset(_) => "asset",
            Self::Str(_) => "string",
            Self::Vec2(_) => "Vec2",
            Self::Vec3(_) => "Vec3",
            Self::Vec4(_) => "Vec4",
            Self::Quat(_) => "Quat",
            Self::Color(_) => "Color",
            Self::Null => "null",
            Self::Obj(_) => "array",
        }
    }
}

/// Where an array lives: the frame arena, or the machine itself while it is suspended.
///
/// The same two places built text can be, for the same reasons (see
/// [`StrRef`]); a handle, so [`Value`] stays `Copy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ObjRef {
    /// In the frame arena.
    Arena(ArenaRef),
    /// Owned by a suspended machine, at this index of what it holds.
    ///
    /// Never seen while the machine runs.
    Held(u32),
}

/// Where a string's characters actually are: the program for a literal, the
/// frame arena for built text.
///
/// A literal costs nothing to name, so a `"hit"` inside a loop does not
/// allocate. Two `StrRef`s comparing unequal says nothing about their text:
/// string `==` resolves both sides first, through
/// [`Machine::resolve_str`](crate::vm::Machine::resolve_str).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StrRef {
    /// A literal, in the program's constant table.
    Const(u32),
    /// Text built while running, in the frame arena.
    Arena(ArenaRef),
    /// Owned by a suspended machine, at this index of its held text.
    ///
    /// Never seen while the machine runs: resuming turns every one back into
    /// [`Arena`](Self::Arena) before the first instruction executes.
    Held(u32),
}

/// Why a string reference did not resolve.
///
/// Neither a [`Fault`](crate::vm::Fault) nor a
/// [`NativeError`](crate::native::NativeError): the VM and an engine function
/// each map it to their own audience.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrError {
    /// The value is not a string at all.
    NotAString(&'static str),
    /// A constant index the running program does not have.
    NotInProgram,
    /// Arena text that is gone — from an earlier frame.
    Gone,
}

/// Returns the text a string value stands for, from the literals or the arena.
///
/// # Errors
///
/// [`StrError::NotAString`] for a value that is not a string,
/// [`StrError::NotInProgram`] for a literal `strings` lacks, and
/// [`StrError::Gone`] for text gone from `arena`.
pub fn resolve_str<'a>(
    value: Value,
    strings: &'a [String],
    arena: &'a Arena,
) -> Result<&'a str, StrError> {
    let reference = value
        .as_str_ref()
        .ok_or(StrError::NotAString(value.type_name()))?;

    match reference {
        StrRef::Const(index) => strings
            .get(index as usize)
            .map(String::as_str)
            .ok_or(StrError::NotInProgram),
        // A string from an earlier frame does not read as whatever landed at
        // its index: the arena's generation catches it.
        StrRef::Arena(handle) => match arena.get(handle) {
            Ok(Object::Str(text)) => Ok(text),
            _ => Err(StrError::Gone),
        },
        // Only a suspended machine holds one, and resuming rewrites it before
        // anything runs: met here, it names text nothing can reach.
        StrRef::Held(_) => Err(StrError::Gone),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_int_reads_back_as_a_float() {
        assert_eq!(Value::Int(3).as_float(), Some(3.0));
        assert_eq!(Value::Float(1.5).as_float(), Some(1.5));
    }

    /// A float must not silently truncate into an integer: the language has no
    /// implicit narrowing, and the VM must not invent one.
    #[test]
    fn a_float_does_not_read_back_as_an_int() {
        assert_eq!(Value::Float(1.5).as_int(), None);
    }

    #[test]
    fn null_is_distinguishable_from_unit() {
        assert!(Value::Null.is_null());
        assert!(!Value::Unit.is_null());
    }

    /// **A register stays twenty-four bytes** with an asset's kind and form in it.
    #[test]
    fn the_vm_value_keeps_its_size() {
        assert_eq!(std::mem::size_of::<Value>(), 24);
        assert_eq!(std::mem::size_of::<khora_core::script::ScriptAsset>(), 20);
    }
}
