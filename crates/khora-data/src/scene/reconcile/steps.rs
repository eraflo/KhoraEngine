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

//! What separates two states of the same part of a scene.

use std::collections::{BTreeSet, HashMap, HashSet};

use khora_core::ecs::PersistentId;

use super::super::record::{same, Record};
use super::super::sheet::PARENT;
use super::rows::{find, parent_of, Rows};
use crate::scene::record::SharedRecord;

/// What brings a part of a scene from one state to another, by the record's ids.
#[derive(Debug, Clone, Default)]
pub(super) struct Steps {
    /// The entities to make, in the scene's order.
    pub(super) gained: Vec<PersistentId>,
    /// The entities to destroy.
    pub(super) lost: Vec<PersistentId>,
    /// The components to give, or to write over, `Parent` aside.
    pub(super) given: Vec<(PersistentId, String, Record)>,
    /// The components to take away, `Parent` aside.
    pub(super) taken: Vec<(PersistentId, String)>,
    /// The entities to hang elsewhere, `None` for a root.
    pub(super) hung: Vec<(PersistentId, Option<PersistentId>)>,
    /// The parents whose children are in another order, with that order.
    pub(super) ordered: Vec<(PersistentId, Vec<PersistentId>)>,
}

impl Steps {
    /// Returns what brings `now` to `then`.
    pub(super) fn between(now: &Rows, then: &Rows) -> Self {
        let held = now.by_entity();
        let kept: HashSet<PersistentId> = then.0.iter().map(|(id, _)| *id).collect();
        let mut steps = Self {
            lost: now
                .0
                .iter()
                .map(|(id, _)| *id)
                .filter(|id| !kept.contains(id))
                .collect(),
            ..Self::default()
        };
        for (id, components) in &then.0 {
            let before = held.get(id).copied();
            if before.is_none() {
                steps.gained.push(*id);
            }
            let before = before.unwrap_or_default();
            steps.step(*id, before, components);
            // One hung from an entity that goes becomes a root, as a load leaves it.
            let parent = parent_of(components)
                .filter(|parent| kept.contains(parent) || !held.contains_key(parent));
            if parent != parent_of(before) {
                steps.hung.push((*id, parent));
            }
        }
        steps.ordered = orders(now, then);
        steps
    }

    /// Returns whether there is nothing to do.
    pub(super) fn is_empty(&self) -> bool {
        self.gained.is_empty()
            && self.lost.is_empty()
            && self.given.is_empty()
            && self.taken.is_empty()
            && self.hung.is_empty()
            && self.ordered.is_empty()
    }

    /// Returns the steps that touch none of the entities `is_away` says, and whom they leave as
    /// they are for it.
    ///
    /// One that would hang from one of those stays where it hangs, or is not made.
    pub(super) fn but_for(
        &self,
        is_away: impl Fn(PersistentId) -> bool,
    ) -> (Self, BTreeSet<PersistentId>) {
        let gained: HashSet<PersistentId> = self.gained.iter().copied().collect();
        let mut unmade = HashSet::new();
        // Until no more is found: a child may come before its parent.
        loop {
            let known = unmade.len();
            for (id, parent) in &self.hung {
                let hangs = |parent| is_away(parent) || unmade.contains(&parent);
                if gained.contains(id) && parent.is_some_and(hangs) {
                    unmade.insert(*id);
                }
            }
            if unmade.len() == known {
                break;
            }
        }
        let mut left: BTreeSet<PersistentId> = unmade.iter().copied().collect();
        let mut is_touched = |id: PersistentId, parent: Option<PersistentId>| {
            let is_left = |id| is_away(id) || unmade.contains(&id);
            let is_touched = !is_left(id) && !parent.is_some_and(is_left);
            if !is_touched {
                left.insert(id);
            }
            is_touched
        };
        let mut steps = self.clone();
        steps.gained.retain(|id| is_touched(*id, None));
        steps.lost.retain(|id| is_touched(*id, None));
        steps.given.retain(|(id, ..)| is_touched(*id, None));
        steps.taken.retain(|(id, _)| is_touched(*id, None));
        steps.hung.retain(|(id, parent)| is_touched(*id, *parent));
        (steps, left)
    }

    /// Adds what brings the components of `id` from `before` to `after`.
    fn step(
        &mut self,
        id: PersistentId,
        before: &[(String, SharedRecord)],
        after: &[(String, SharedRecord)],
    ) {
        for (name, value) in after {
            if name != PARENT && !find(before, name).is_some_and(|known| same(known, value)) {
                self.given.push((id, name.clone(), (**value).clone()));
            }
        }
        for (name, _) in before {
            if name != PARENT && find(after, name).is_none() {
                self.taken.push((id, name.clone()));
            }
        }
    }
}

/// Returns the children, in `then`'s order, of each parent whose children `now` lists otherwise.
fn orders(now: &Rows, then: &Rows) -> Vec<(PersistentId, Vec<PersistentId>)> {
    let before = children_in(now);
    let after = children_in(then);
    then.0
        .iter()
        .filter_map(|(id, _)| {
            let children = after.get(id)?;
            (before.get(id) != Some(children)).then(|| (*id, children.clone()))
        })
        .collect()
}

/// Returns the children of each parent, in the order of `rows`.
fn children_in(rows: &Rows) -> HashMap<PersistentId, Vec<PersistentId>> {
    let mut children: HashMap<PersistentId, Vec<PersistentId>> = HashMap::new();
    for (id, components) in &rows.0 {
        if let Some(parent) = parent_of(components) {
            children.entry(parent).or_default().push(*id);
        }
    }
    children
}
