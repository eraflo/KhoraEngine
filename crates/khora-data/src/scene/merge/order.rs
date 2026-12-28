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

//! The order of a merged scene's entities, the same whoever merges.

use std::collections::{HashMap, HashSet};

use khora_core::ecs::PersistentId;

use super::side::Side;
use crate::scene::sheet::{place, places, ChildOrder};

/// The children of each parent, those of a member of an imprint included.
type Children = HashMap<Option<PersistentId>, Vec<PersistentId>>;

/// Returns the entities of `parents`, the merged scene's, in the order a file lists them.
///
/// Each parent's children take the order of one side, the other's places laid
/// over it. Which one is told by the two orders, not by who merges.
pub(super) fn ordered(
    base: &Side<'_>,
    ours: &Side<'_>,
    theirs: &Side<'_>,
    parents: &HashMap<PersistentId, Option<PersistentId>>,
) -> Vec<PersistentId> {
    let is_ours_first = ours.record.entities <= theirs.record.entities;
    let (below, above) = if is_ours_first {
        (ours, theirs)
    } else {
        (theirs, ours)
    };
    let mut listed = HashSet::new();
    let all = below.record.entities.iter().chain(&above.record.entities);
    let all: Vec<PersistentId> = all
        .filter(|id| parents.contains_key(id) && listed.insert(**id))
        .copied()
        .collect();
    let hangs_as = |side: &Side<'_>, other: &Side<'_>| {
        side.record.entities == other.record.entities && side.parents == other.parents
    };
    for (still, moved) in [(below, above), (above, below)] {
        // One moved and the other did not: its order stands, where it put what hangs
        // from a member no list has included.
        let is_whole = all.len() == moved.record.entities.len();
        if is_whole && (hangs_as(still, base) || hangs_as(still, moved)) {
            return moved.record.entities.clone();
        }
    }

    let mut children = children_of(&all, |id| parents[&id]);
    let of =
        |side: &Side<'_>| children_of(&side.record.entities, |id| side.parents.get(&id).copied());
    let (was, under, over) = (of(base), of(below), of(above));
    for (parent, siblings) in &mut children {
        let of = |side: &'_ Children| side.get(parent).cloned().unwrap_or_default();
        let (was, under, over) = (of(&was), of(&under), of(&over));
        *siblings = laid(siblings, [&was, &under], &over);
    }

    // The trees from their roots, then what hangs from a member no list has.
    let mut ordered = children.remove(&None).unwrap_or_default();
    let adrift = all.iter().filter_map(|id| parents[id]);
    let mut adrift = adrift.filter(|parent| !parents.contains_key(parent));
    let mut next = 0;
    loop {
        while next < ordered.len() {
            ordered.extend(children.remove(&Some(ordered[next])).unwrap_or_default());
            next += 1;
        }
        let Some(member) = adrift.next() else { break };
        ordered.extend(children.remove(&Some(member)).unwrap_or_default());
    }
    // On a loop a damaged file held: no root reaches them.
    let reached: HashSet<PersistentId> = ordered.iter().copied().collect();
    ordered.extend(all.iter().filter(|id| !reached.contains(id)));
    ordered
}

/// Returns `entities` in the order `under` has them, the places `over` moved in `was` laid over it.
///
/// One `under` does not have is placed as `over` has it, else last.
fn laid(
    entities: &[PersistentId],
    [was, under]: [&[PersistentId]; 2],
    over: &[PersistentId],
) -> Vec<PersistentId> {
    let is_there: HashSet<PersistentId> = entities.iter().copied().collect();
    let ranked: HashSet<PersistentId> = under.iter().copied().collect();
    let mut laid: Vec<PersistentId> = under.to_vec();
    laid.retain(|id| is_there.contains(id));
    laid.extend(entities.iter().filter(|id| !ranked.contains(id)));
    let mut was = was.to_vec();
    was.retain(|id| ranked.contains(id));
    place(&mut laid, &places(&was, over));
    laid
}

/// Merges the places two sides give among each parent's children.
pub(super) fn merge_orders(
    base: &[ChildOrder],
    ours: &[ChildOrder],
    theirs: &[ChildOrder],
) -> Vec<ChildOrder> {
    fn of(orders: &[ChildOrder], parent: Option<PersistentId>) -> Option<&ChildOrder> {
        orders.iter().find(|order| order.parent == parent)
    }
    let mut parents: Vec<Option<PersistentId>> = ours
        .iter()
        .chain(theirs)
        .map(|order| order.parent)
        .collect();
    parents.sort();
    parents.dedup();
    parents
        .into_iter()
        .filter_map(|parent| {
            let (was, our, their) = (of(base, parent), of(ours, parent), of(theirs, parent));
            if our == their || was == their {
                return our.cloned();
            }
            if was == our {
                return their.cloned();
            }
            let (Some(our), Some(their)) = (our, their) else {
                return our.or(their).cloned();
            };
            let key = |order: &ChildOrder| -> Vec<_> {
                let places = order.placed.iter();
                places
                    .map(|place| (place.child, place.after, place.before))
                    .collect()
            };
            let (first, second) = if key(our) <= key(their) {
                (our, their)
            } else {
                (their, our)
            };
            let mut merged = first.clone();
            let placed: HashSet<PersistentId> =
                first.placed.iter().map(|place| place.child).collect();
            let others = second.placed.iter();
            merged
                .placed
                .extend(others.filter(|place| !placed.contains(&place.child)));
            Some(merged)
        })
        .collect()
}

fn children_of(
    entities: &[PersistentId],
    parent: impl Fn(PersistentId) -> Option<PersistentId>,
) -> Children {
    let mut children = Children::new();
    for id in entities {
        children.entry(parent(*id)).or_default().push(*id);
    }
    children
}
