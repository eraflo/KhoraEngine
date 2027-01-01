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

//! [`ChildOrder`], the places a sheet gives among a parent's children.

use std::collections::{HashMap, HashSet};

use khora_core::ecs::PersistentId;
use serde::{Deserialize, Serialize};

/// The children of one parent a sheet places otherwise than the level does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChildOrder {
    /// The parent; `None` for the entities that have none.
    pub parent: Option<PersistentId>,
    /// The children placed, in the order to place them.
    pub placed: Vec<Placed>,
}

/// One child, and the sibling it comes right after.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placed {
    /// The child.
    pub child: PersistentId,
    /// The sibling it follows; `None` when it comes first.
    pub after: Option<PersistentId>,
    /// The next sibling that is not placed, for the first of those placed in a row:
    /// the row is found by it once the sibling it follows is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<PersistentId>,
}

/// Returns the places that turn `base` into `now`, two orders of a parent's children.
///
/// The longest run of children still in `base`'s order is left out: only the
/// others moved. What `base` alone lists is no matter.
pub(in crate::scene) fn places(base: &[PersistentId], now: &[PersistentId]) -> Vec<Placed> {
    if base == now {
        return Vec::new();
    }
    let ranks: HashMap<PersistentId, usize> = base
        .iter()
        .enumerate()
        .map(|(rank, child)| (*child, rank))
        .collect();
    let ranked: Vec<Option<usize>> = now.iter().map(|child| ranks.get(child).copied()).collect();
    let kept = longest_run(&ranked);
    placed_among(now, |index| !kept.contains(&index))
}

/// Returns the place, among `children`, of each one whose index `is_placed` picks.
pub(in crate::scene) fn placed_among(
    children: &[PersistentId],
    is_placed: impl Fn(usize) -> bool,
) -> Vec<Placed> {
    let mut placed: Vec<Placed> = Vec::new();
    for (index, child) in children.iter().enumerate() {
        if !is_placed(index) {
            continue;
        }
        let previous = index.checked_sub(1);
        // One that follows another placed one is found by it: the first of them is enough.
        let leads = previous.is_some_and(|previous| !is_placed(previous));
        let before = leads
            .then(|| (index + 1..children.len()).find(|other| !is_placed(*other)))
            .flatten();
        placed.push(Placed {
            child: *child,
            after: previous.map(|previous| children[previous]),
            before: before.map(|before| children[before]),
        });
    }
    placed
}

/// Puts each child `placed` names among `children` right after its sibling, in turn.
///
/// One whose sibling is gone goes where that one would stand, else right before the
/// one it came before, else last. One that is not a child there is no matter.
pub(in crate::scene) fn place(children: &mut Vec<PersistentId>, placed: &[Placed]) {
    let mut waiting: HashSet<PersistentId> = placed.iter().map(|place| place.child).collect();
    let there: HashSet<PersistentId> = children.iter().copied().collect();
    waiting.retain(|child| there.contains(child));
    if waiting.is_empty() {
        return;
    }

    // Who follows whom, `None` before the first: each child is put in without
    // moving the others.
    let mut next: HashMap<Option<PersistentId>, PersistentId> = HashMap::new();
    let mut previous: HashMap<PersistentId, Option<PersistentId>> = HashMap::new();
    let mut last = None;
    for child in children.iter().filter(|child| !waiting.contains(child)) {
        next.insert(last, *child);
        previous.insert(*child, last);
        last = Some(*child);
    }
    // A child that is gone still tells where those that followed it stand.
    let mut gone: HashMap<PersistentId, Option<PersistentId>> = HashMap::new();
    for Placed {
        child,
        after,
        before,
    } in placed
    {
        let at = match after {
            None => None,
            Some(after) if previous.contains_key(after) => Some(*after),
            Some(after) => gone.get(after).copied().unwrap_or_else(|| {
                let before = before.and_then(|before| previous.get(&before));
                before.copied().unwrap_or(last)
            }),
        };
        if !waiting.remove(child) {
            if !there.contains(child) {
                gone.insert(*child, at);
            }
            continue;
        }
        if let Some(follower) = next.insert(at, *child) {
            next.insert(Some(*child), follower);
            previous.insert(follower, Some(*child));
        }
        previous.insert(*child, at);
        if at == last {
            last = Some(*child);
        }
    }

    children.clear();
    let mut at = None;
    while let Some(child) = next.get(&at) {
        children.push(*child);
        at = Some(*child);
    }
}

/// Returns the indices of the longest increasing run of `ranks`, gaps allowed.
pub(super) fn longest_run(ranks: &[Option<usize>]) -> HashSet<usize> {
    // `ends[n]` is where the run of n + 1 items that ends lowest ends.
    let mut ends: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = vec![None; ranks.len()];
    for (index, rank) in ranks.iter().enumerate() {
        if rank.is_none() {
            continue;
        }
        let length = ends.partition_point(|end| ranks[*end] < *rank);
        before[index] = length.checked_sub(1).map(|shorter| ends[shorter]);
        if length == ends.len() {
            ends.push(index);
        } else {
            ends[length] = index;
        }
    }
    std::iter::successors(ends.last().copied(), |index| before[*index]).collect()
}
