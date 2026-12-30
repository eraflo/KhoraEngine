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
pub(in crate::scene) const PARENT: &str = "Parent";

/// The children of each parent, in order; the roots under `None`.
pub(in crate::scene) type Children = HashMap<Option<PersistentId>, Vec<PersistentId>>;

/// Returns the entity a `Parent` component names.
pub(in crate::scene) fn named_by(parent: &Record) -> Option<PersistentId> {
    match bare(parent) {
        Record::Entity(EntityRef::Id(id)) => Some(*id),
        _ => None,
    }
}

/// Returns the children of each parent, siblings in the order of `entities`.
pub(in crate::scene) fn children_of(
    entities: &[PersistentId],
    parent: impl Fn(PersistentId) -> Option<PersistentId>,
) -> Children {
    let mut children = Children::new();
    for entity in entities {
        children.entry(parent(*entity)).or_default().push(*entity);
    }
    children
}

/// Undoes the moves that close a loop, and returns the entities they were of.
///
/// `parents` is who hangs from whom, `moved` the entities a merge hung elsewhere than
/// `former` says they did; the first of `entities` on a loop goes back there. A loop no
/// move closes is left as it is.
pub(in crate::scene) fn undo_loops(
    entities: &[PersistentId],
    parents: &mut HashMap<PersistentId, PersistentId>,
    mut moved: HashSet<PersistentId>,
    former: impl Fn(PersistentId) -> Option<PersistentId>,
) -> Vec<PersistentId> {
    let mut undone = Vec::new();
    if moved.is_empty() {
        return undone;
    }
    let ranks: HashMap<PersistentId, usize> = entities
        .iter()
        .enumerate()
        .map(|(rank, id)| (*id, rank))
        .collect();
    // The entities whose chain was followed to its end.
    let mut settled: HashSet<PersistentId> = HashSet::new();
    for start in entities {
        let mut chain: Vec<PersistentId> = Vec::new();
        let mut on_chain: HashMap<PersistentId, usize> = HashMap::new();
        let mut at = Some(*start);
        while let Some(id) = at.filter(|id| !settled.contains(id)) {
            if let Some(from) = on_chain.get(&id) {
                let closing = (*from..chain.len())
                    .filter(|index| moved.contains(&chain[*index]))
                    .min_by_key(|index| ranks.get(&chain[*index]));
                let Some(closing) = closing else { break };
                // The chain up to it stands; it goes on from its new parent.
                for dropped in chain.drain(closing + 1..) {
                    on_chain.remove(&dropped);
                }
                let closing = chain[closing];
                moved.remove(&closing);
                undone.push(closing);
                at = former(closing);
                match at {
                    Some(parent) => parents.insert(closing, parent),
                    None => parents.remove(&closing),
                };
                continue;
            }
            on_chain.insert(id, chain.len());
            chain.push(id);
            at = parents.get(&id).copied();
        }
        settled.extend(chain);
    }
    undone
}

/// Returns `entities` as a capture lists them: the roots, then breadth first.
///
/// One no root reaches, on a loop a damaged level holds, comes after the trees.
pub(in crate::scene) fn listed(
    entities: &[PersistentId],
    children: &Children,
) -> Vec<PersistentId> {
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
