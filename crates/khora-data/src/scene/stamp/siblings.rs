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

//! The order of an imprint's siblings: where its members sit among the other
//! children of a parent, written when it is collapsed, put back when expanded.

use std::collections::{HashMap, HashSet, VecDeque};

use khora_core::ecs::PersistentId;

use super::super::entity_refs::parent_in;
use super::super::sheet::{place, placed_among, places, ChildOrder, Placed};
use crate::scene::load::pages::OwnedComponents;

/// The children of each parent, in order; under `None`, the entities that have none.
pub(super) type Children = HashMap<Option<PersistentId>, Vec<PersistentId>>;

/// Returns each parent's children in `entities`' order.
///
/// An entity whose parent is not among `entities` is with those that have none.
pub(super) fn children_of(
    entities: &[PersistentId],
    rows: &HashMap<PersistentId, OwnedComponents>,
) -> Children {
    let held: HashSet<PersistentId> = entities.iter().copied().collect();
    let mut children = Children::new();
    for id in entities {
        let parent = rows.get(id).and_then(|components| parent_in(components));
        let parent = parent.filter(|parent| held.contains(parent));
        children.entry(parent).or_default().push(*id);
    }
    children
}

/// Returns where the `members` of the imprint rooted at `root` sit among `scene`'s children.
///
/// Under a member, every child its stamp does not place there alike, the scene's own too.
/// Under another entity, the members hung there; the root stands where the scene lists it.
/// `parent` and `position` say what an entity of the scene hangs from, and where it is
/// listed: only the parents the imprint has something to do with are read.
pub(super) fn orders(
    root: PersistentId,
    members: &HashSet<PersistentId>,
    stamp: &Children,
    scene: &Children,
    parent: impl Fn(PersistentId) -> Option<PersistentId>,
    position: &HashMap<PersistentId, usize>,
) -> Vec<ChildOrder> {
    let hung = members.iter().filter(|id| **id != root);
    let above: HashSet<Option<PersistentId>> = hung
        .map(|id| parent(*id).filter(|parent| position.contains_key(parent)))
        .chain(members.iter().copied().map(Some))
        .collect();
    let mut above: Vec<Option<PersistentId>> = above.into_iter().collect();
    // Those with no parent first, then as the scene lists them.
    above.sort_by_key(|parent| parent.map(|parent| position.get(&parent)));
    above
        .into_iter()
        .filter_map(|parent| {
            let children = scene.get(&parent)?;
            let placed = if parent.is_some_and(|parent| members.contains(&parent)) {
                places(stamp.get(&parent).map_or(&[][..], Vec::as_slice), children)
            } else {
                placed_among(children, |index| {
                    members.contains(&children[index]) && children[index] != root
                })
            };
            (!placed.is_empty()).then_some(ChildOrder { parent, placed })
        })
        .collect()
}

/// Puts the children `orders` places back among their siblings, within `entities`.
///
/// Reordering the record is enough: a hierarchy rebuilds a parent's children in
/// the order its record lists them.
pub(super) fn restore<'r>(
    entities: &mut [PersistentId],
    rows: &HashMap<PersistentId, OwnedComponents>,
    orders: impl IntoIterator<Item = &'r ChildOrder>,
) {
    let mut placed: HashMap<Option<PersistentId>, Vec<Placed>> = HashMap::new();
    for order in orders {
        placed
            .entry(order.parent)
            .or_default()
            .extend(&order.placed);
    }
    if placed.is_empty() {
        return;
    }
    let children = children_of(entities, rows);
    let at: HashMap<PersistentId, usize> = entities
        .iter()
        .enumerate()
        .map(|(at, id)| (*id, at))
        .collect();
    for (parent, placed) in placed {
        let Some(siblings) = children.get(&parent) else {
            continue;
        };
        let mut ordered = siblings.clone();
        place(&mut ordered, &in_turn(placed));
        // The siblings are listed in the order of `entities`: their places are too.
        for (sibling, id) in siblings.iter().zip(ordered) {
            entities[at[sibling]] = id;
        }
    }
}

/// Returns `placed` with each child after the sibling it follows, each child once.
///
/// Two imprints each say where their own members sit, some after one another's.
fn in_turn(placed: Vec<Placed>) -> Vec<Placed> {
    let mut waiting: HashSet<PersistentId> = HashSet::new();
    let once: Vec<Placed> = placed
        .into_iter()
        .filter(|place| waiting.insert(place.child))
        .collect();
    let mut followers: HashMap<PersistentId, Vec<Placed>> = HashMap::new();
    let mut ready: VecDeque<Placed> = VecDeque::new();
    for place in &once {
        match place.after.filter(|after| waiting.contains(after)) {
            Some(after) => followers.entry(after).or_default().push(*place),
            None => ready.push_back(*place),
        }
    }
    let mut ordered = Vec::with_capacity(once.len());
    while let Some(place) = ready.pop_front() {
        waiting.remove(&place.child);
        ordered.push(place);
        ready.extend(followers.remove(&place.child).into_iter().flatten());
    }
    // Children that follow one another in a circle, from two sheets that disagree.
    ordered.extend(
        once.into_iter()
            .filter(|place| waiting.contains(&place.child)),
    );
    ordered
}
