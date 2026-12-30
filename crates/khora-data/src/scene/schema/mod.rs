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

//! The schema a value is written in, as serde sees it, and its fingerprint.
//!
//! See the book: reference/formats.md, "Snapshot layout".

mod absence;
mod access;
mod adjacent;
mod asset_path;
mod asset_step;
mod container;
mod elements;
mod entry;
mod expecting;
mod fields;
mod format;
mod one;
mod path_walk;
mod payload;
mod progress;
mod shape_refusal;
mod state;
mod trace;
mod trace_summary;
mod traced;
mod tracer;
mod typing;

use std::collections::BTreeMap;
use std::fmt;

use serde::de::DeserializeOwned;

use super::record::ENTITY_NAME;

pub use asset_path::AssetPath;
pub use asset_step::AssetStep;
pub(crate) use container::Container;
pub(crate) use expecting::reads_unit_variant;
pub(crate) use fields::Fields;
pub(crate) use format::Format;
use path_walk::PathWalk;
pub(crate) use payload::Payload;
pub use trace_summary::TraceSummary;
pub use traced::{traced_once, Traced};
pub(crate) use typing::Typing;

/// A container's identity within one trace: its serde name and its visitor's type.
///
/// Two types of the same name are two containers. Only the name is ever written.
pub(crate) type Key = (&'static str, &'static str);

/// The serde format of a type: a canonical tree whose `Display` is its canonical text.
///
/// The text, with no spaces: primitives by name (`bool`, `i8` … `u64`, `f32`,
/// `f64`, `char`, `string`, `bytes`, `unit`); `option<T>`, `seq<T>`, `map<K,V>`,
/// `tuple(T,U)`; `struct Name{a:T}`, `struct Name`, `struct Name(T,U)`;
/// `enum Name{A,B(T),C(T,U),D{x:T}}` in declaration order, or
/// `enum Name{A,B,Older}(,(T))` when a variant has older names; a value writing its
/// own record that names an asset, `struct Name<kind#local>(T)`, its local
/// source's schema fingerprint in hex. A recursive type met again while it is
/// being written is its name alone. The text, and so the fingerprint, is the
/// same on every run and every build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schema {
    root: Format,
    containers: BTreeMap<Key, Container>,
    /// Whether every value of the type was traced. A type whose trace could
    /// not finish is described only in part, and says so in its text.
    complete: bool,
    /// The first shape the type holds that only a self-describing input can
    /// read, described for a person.
    unsupported: Option<String>,
    /// The first field whose value refused every value the trace answered,
    /// described for a person.
    stopped_at: Option<String>,
}

impl Schema {
    /// Returns the 64-bit FNV-1a fingerprint of the canonical text.
    pub fn fingerprint(&self) -> u64 {
        fingerprint_of(&self.to_string())
    }

    /// Returns whether every value of the type was traced.
    pub fn is_complete(&self) -> bool {
        self.complete
    }

    /// Returns the first shape the type holds that only a self-describing
    /// input can read (`deserialize_any`), described for a person.
    ///
    /// Such a type is never traced in full.
    pub fn unsupported_shape(&self) -> Option<&str> {
        self.unsupported.as_deref()
    }

    /// Returns the first field whose value refused every value the trace
    /// answered, described for a person.
    ///
    /// The trace stops there, so a type with such a field is never traced in full.
    pub fn stopped_at(&self) -> Option<&str> {
        self.stopped_at.as_deref()
    }

    /// Returns whether a value of the type can name an asset, at any depth.
    pub fn names_assets(&self) -> bool {
        self.containers
            .values()
            .any(|container| matches!(container, Container::Own { .. }))
    }

    /// Returns whether a value of the type can name an entity, at any depth.
    pub(super) fn names_entities(&self) -> bool {
        self.containers.keys().any(|key| key.0 == ENTITY_NAME)
    }
}

impl Schema {
    /// Returns where a value of the schema's type holds asset references, each with its kind.
    ///
    /// A struct's fields are named by the names it is read under. A struct read
    /// under older names too lists more names than fields, so its fields cannot
    /// be told apart by name: `root_fields`, the root struct's current names in
    /// order, names its fields (`#[derive(Component)]` gives them); a nested
    /// struct with older names is not walked. A reference inside a tuple or an
    /// enum's variant has no step to reach it and is not listed.
    pub fn asset_paths(&self, root_fields: &[&'static str]) -> Vec<AssetPath> {
        let mut walk = PathWalk::default();
        self.collect_asset_paths(&self.root, root_fields, &mut walk);
        walk.paths
    }

    /// Adds to `walk.paths` the references `format` holds, reached by `walk.steps`.
    ///
    /// `fields_named` names `format`'s fields when it is a struct read under older names too.
    fn collect_asset_paths(
        &self,
        format: &Format,
        fields_named: &[&'static str],
        walk: &mut PathWalk,
    ) {
        match format {
            Format::Option(held) => self.step_into(AssetStep::Some, held, walk),
            Format::Seq(item) => self.step_into(AssetStep::Item, item, walk),
            Format::Map(_, value) => self.step_into(AssetStep::Value, value, walk),
            Format::Named(key) => {
                if walk.open.contains(key) {
                    return;
                }
                match self.containers.get(key) {
                    Some(Container::Own { kind, .. }) => walk.paths.push(AssetPath {
                        steps: walk.steps.clone(),
                        kind: *kind,
                    }),
                    Some(Container::Struct(fields)) => {
                        let names = if fields_named.len() == fields.formats.len() {
                            fields_named
                        } else if fields.names.len() == fields.formats.len() {
                            fields.names
                        } else {
                            return;
                        };
                        walk.open.push(*key);
                        for (name, field) in names.iter().zip(&fields.formats) {
                            self.step_into(AssetStep::Field(name), field, walk);
                        }
                        walk.open.pop();
                    }
                    _ => {}
                }
            }
            Format::Primitive(_) | Format::Tuple(_) | Format::Unknown => {}
        }
    }

    /// Adds the references `format` holds, one `step` further down.
    fn step_into(&self, step: AssetStep, format: &Format, walk: &mut PathWalk) {
        walk.steps.push(step);
        self.collect_asset_paths(format, &[], walk);
        walk.steps.pop();
    }
}

impl fmt::Display for Schema {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write_format(f, &self.root, &mut Vec::new())?;
        if !self.complete {
            f.write_str("!incomplete")?;
        }
        Ok(())
    }
}

impl Schema {
    fn write_format(
        &self,
        f: &mut fmt::Formatter<'_>,
        format: &Format,
        open: &mut Vec<Key>,
    ) -> fmt::Result {
        match format {
            Format::Primitive(name) => f.write_str(name),
            Format::Option(inner) => {
                f.write_str("option<")?;
                self.write_format(f, inner, open)?;
                f.write_str(">")
            }
            Format::Seq(inner) => {
                f.write_str("seq<")?;
                self.write_format(f, inner, open)?;
                f.write_str(">")
            }
            Format::Map(key, value) => {
                f.write_str("map<")?;
                self.write_format(f, key, open)?;
                f.write_str(",")?;
                self.write_format(f, value, open)?;
                f.write_str(">")
            }
            Format::Tuple(items) => {
                f.write_str("tuple")?;
                self.write_list(f, items, open)
            }
            Format::Unknown => f.write_str("?"),
            Format::Named(key) => {
                let Some(container) = self.containers.get(key) else {
                    return f.write_str(key.0);
                };
                if open.contains(key) {
                    return f.write_str(key.0);
                }
                open.push(*key);
                let written = self.write_container(f, key.0, container, open);
                open.pop();
                written
            }
        }
    }

    fn write_container(
        &self,
        f: &mut fmt::Formatter<'_>,
        name: &str,
        container: &Container,
        open: &mut Vec<Key>,
    ) -> fmt::Result {
        match container {
            Container::Unit => write!(f, "struct {name}"),
            Container::Tuple(items) => {
                write!(f, "struct {name}")?;
                self.write_list(f, items, open)
            }
            Container::Struct(fields) => {
                write!(f, "struct {name}")?;
                self.write_fields(f, fields, open)
            }
            Container::Own { held, kind, local } => {
                write!(f, "struct {name}<{}#{local:016x}>", kind.name())?;
                self.write_list(f, std::slice::from_ref(held), open)
            }
            Container::Enum { names, payloads } => {
                write!(f, "enum {name}{{")?;
                for (index, (names, payload)) in names.iter().zip(payloads).enumerate() {
                    if index > 0 {
                        f.write_str(",")?;
                    }
                    f.write_str(&names.join("|"))?;
                    self.write_payload(f, payload.as_ref(), open)?;
                }
                f.write_str("}")
            }
        }
    }

    /// Writes what a variant carries: nothing for a unit variant, `?` for one not traced.
    fn write_payload(
        &self,
        f: &mut fmt::Formatter<'_>,
        payload: Option<&Payload>,
        open: &mut Vec<Key>,
    ) -> fmt::Result {
        match payload {
            Some(Payload::Unit) => Ok(()),
            Some(Payload::Tuple(items)) => self.write_list(f, items, open),
            Some(Payload::Struct(fields)) => self.write_fields(f, fields, open),
            None => f.write_str("?"),
        }
    }

    fn write_list(
        &self,
        f: &mut fmt::Formatter<'_>,
        items: &[Format],
        open: &mut Vec<Key>,
    ) -> fmt::Result {
        f.write_str("(")?;
        for (index, item) in items.iter().enumerate() {
            if index > 0 {
                f.write_str(",")?;
            }
            self.write_format(f, item, open)?;
        }
        f.write_str(")")
    }

    /// Writes `{a:T,b:U}`, or every name then the formats for a struct with older names.
    ///
    /// The second form reads `{reserve,points,regen}(f32,f32)`: serde lists the
    /// older names beside the current ones, so names and formats do not pair up.
    fn write_fields(
        &self,
        f: &mut fmt::Formatter<'_>,
        fields: &Fields,
        open: &mut Vec<Key>,
    ) -> fmt::Result {
        if fields.names.len() == fields.formats.len() {
            f.write_str("{")?;
            for (index, (field, format)) in fields.names.iter().zip(&fields.formats).enumerate() {
                if index > 0 {
                    f.write_str(",")?;
                }
                write!(f, "{field}:")?;
                self.write_format(f, format, open)?;
            }
            return f.write_str("}");
        }
        write!(f, "{{{}}}", fields.names.join(","))?;
        self.write_list(f, &fields.formats, open)
    }
}

/// Returns the 64-bit FNV-1a of `text`, the fingerprint of a schema or of several combined.
pub fn fingerprint_of(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Traces the serde format of `T`.
///
/// A type that cannot be traced in full returns a schema whose
/// [`is_complete`](Schema::is_complete) is false: one whose trace could not
/// end, one with a field or a variant no placeholder reads
/// ([`stopped_at`](Schema::stopped_at)), one holding a shape only a
/// self-describing input reads ([`unsupported_shape`](Schema::unsupported_shape)).
pub fn schema_of<T: DeserializeOwned>() -> Schema {
    let trace = trace::trace::<T>();
    Schema {
        root: trace.root,
        containers: trace.containers,
        complete: trace.complete,
        unsupported: trace.unsupported,
        stopped_at: trace.stopped_at,
    }
}

#[cfg(test)]
mod tests;
