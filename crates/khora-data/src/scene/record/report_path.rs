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

//! Where a report says something happened in a value.

use std::collections::HashMap;

use khora_core::ecs::PersistentId;

use super::{EntityRef, Record};

/// Where the walk is in a value: told as text only where there is something to report.
pub(super) enum Path<'p> {
    /// The value itself.
    Root,
    /// A field, or what a variant carries.
    Field(&'p Path<'p>, &'p str),
    /// An element of a sequence.
    Index(&'p Path<'p>, usize),
    /// The entry of a map under a key.
    Entry(&'p Path<'p>, &'p Record),
}

impl Path<'_> {
    /// Returns the place as a report writes it: `lights[2].range`.
    pub(super) fn text(&self) -> String {
        match self {
            Self::Root => String::new(),
            Self::Field(of, name) => join(&of.text(), name),
            Self::Index(of, index) => format!("{}[{index}]", of.text()),
            Self::Entry(of, key) => format!("{}{}", of.text(), key_label(key)),
        }
    }
}

/// Returns `path` extended by a field or variant name.
pub(super) fn join(path: &str, name: &str) -> String {
    if path.is_empty() {
        name.to_owned()
    } else {
        format!("{path}.{name}")
    }
}

/// Returns a map key as a path step.
fn key_label(key: &Record) -> String {
    match key {
        Record::I64(v) => format!("[{v}]"),
        Record::U64(v) => format!("[{v}]"),
        Record::Str(v) => format!("[{v:?}]"),
        Record::Char(v) => format!("[{v:?}]"),
        Record::Bool(v) => format!("[{v}]"),
        Record::Variant { variant, .. } => format!("[{variant}]"),
        Record::Entity(EntityRef::Id(id)) => entity_key(*id),
        _ => "[?]".to_owned(),
    }
}

fn entity_key(id: PersistentId) -> String {
    format!("[#{:x}]", id.to_bits())
}

/// Returns `path` with the entities keying the maps it goes through re-keyed by `map`.
pub(super) fn re_keyed(path: &str, map: &HashMap<PersistentId, PersistentId>) -> String {
    let mut parts = path.split("[#");
    let mut text = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let known = part.split_once(']').and_then(|(id, rest)| {
            let bits = u64::from_str_radix(id, 16).ok()?;
            let to = map.get(&PersistentId::from_bits(bits))?;
            Some((entity_key(*to), rest))
        });
        match known {
            Some((key, rest)) => text.extend([&key, rest]),
            None => text.extend(["[#", part]),
        }
    }
    text
}
