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

//! Who hangs from whom in a record, and the order a capture lists them in.

use std::collections::{HashMap, HashSet};

use khora_core::ecs::PersistentId;

use super::leaves::bare;
use crate::scene::record::{EntityRef, Record};

/// The name of the component an entity hangs from another by.
pub(super) const PARENT: &str = "Parent";

/// The children of each parent, in order; the roots under `None`.
pub(super) type Children = HashMap<Option<PersistentId>, Vec<PersistentId>>;

/// Returns the entity a `Parent` component names.
pub(super) fn named_by(parent: &Record) -> Option<PersistentId> {
    match bare(parent) {
        Record::Entity(EntityRef::Id(id)) => Some(*id),
        _ => None,
    }
}

/// Returns the children of each parent, siblings in the order of `entities`.
pub(super) fn children_of(
    entities: &[PersistentId],
    parent: impl Fn(PersistentId) -> Option<PersistentId>,
) -> Children {
    let mut children = Children::new();
    for entity in entities {
        children.entry(parent(*entity)).or_default().push(*entity);
    }
    children
}

/// Returns `entities` as a capture lists them: the roots, then breadth first.
///
/// One no root reaches, on a loop a damaged level holds, comes after the trees.
pub(super) fn listed(entities: &[PersistentId], children: &Children) -> Vec<PersistentId> {
    let mut listed = children.get(&None).cloned().unwrap_or_default();
    let mut next = 0;
    while next < listed.len() {
        if let Some(under) = children.get(&Some(listed[next])) {
            listed.extend(under);
        }
        next += 1;
    }
    if listed.len() < entities.len() {
        let reached: HashSet<PersistentId> = listed.iter().copied().collect();
        listed.extend(entities.iter().filter(|entity| !reached.contains(entity)));
    }
    listed
}
