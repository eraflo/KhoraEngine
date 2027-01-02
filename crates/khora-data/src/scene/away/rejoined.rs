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

//! Putting those caught up back among the others a sheet draws: each once, in a tree, in order.

use std::collections::{HashMap, HashSet};

use khora_core::ecs::PersistentId;

use crate::scene::declared::described;
use crate::scene::entity_refs::parent_in;
use crate::scene::load::pages::OwnedComponents;
use crate::scene::load::pages::{components_of, owned, Pages};
use crate::scene::sheet::{children_of, listed, undo_loops, PARENT};
use crate::scene::SceneRecord;

/// Returns `drawn` with the entities of `merged` as `merged` has them, those it lacked too, and
/// the ones hung back where they were.
///
/// Those that hang from one of `merged` are in its order, the others keeping their place. One
/// whose new place closes a loop with where the others hang goes back.
pub(super) fn rejoined(
    drawn: &SceneRecord,
    merged: &SceneRecord,
) -> (SceneRecord, Vec<PersistentId>) {
    let known: HashSet<PersistentId> = drawn.entities.iter().copied().collect();
    let new = merged.entities.iter().filter(|id| !known.contains(id));
    let entities: Vec<PersistentId> = drawn.entities.iter().chain(new).copied().collect();
    let within: HashSet<PersistentId> = entities.iter().copied().collect();

    let held_in = |record: &SceneRecord| {
        let held = components_of(record).into_iter();
        let held = held.map(|(id, components)| (id, owned(&components)));
        held.collect::<HashMap<PersistentId, OwnedComponents>>()
    };
    let parents_in = |held: &HashMap<PersistentId, OwnedComponents>| {
        let parents = held.iter();
        let parents = parents.filter_map(|(id, held)| Some((*id, parent_in(held)?)));
        parents
            .filter(|(_, parent)| within.contains(parent))
            .collect::<HashMap<_, _>>()
    };
    let former = held_in(drawn);
    let mut held = former.clone();
    let mut others = held_in(merged);
    for id in &merged.entities {
        held.insert(*id, others.remove(id).unwrap_or_default());
    }

    let were = parents_in(&former);
    let mut parents = parents_in(&held);
    let is_moved = |id: &&PersistentId| parents.get(id) != were.get(id);
    let moved = merged.entities.iter().filter(is_moved).copied().collect();
    let undone = undo_loops(&entities, &mut parents, moved, |id| were.get(&id).copied());
    for id in &undone {
        let was = former.get(id).into_iter().flatten();
        let was = was.filter(|(name, _)| name == PARENT).cloned();
        if let Some(held) = held.get_mut(id) {
            held.retain(|(name, _)| name != PARENT);
            held.extend(was);
        }
    }

    let mut children = children_of(&entities, |id| parents.get(&id).copied());
    let of_merged = children_of(&merged.entities, |id| parents.get(&id).copied());
    for (parent, order) in of_merged {
        // The roots are the game's to order: each hangs, or not, from one that is not its level's.
        let is_said = parent.is_some_and(|parent| merged.entities.contains(&parent));
        if let Some(children) = children.get_mut(&parent).filter(|_| is_said) {
            *children = in_order(children, &order, &known);
        }
    }
    let entities = listed(&entities, &children);
    let mut pages = Pages::default();
    for id in &entities {
        pages.push(*id, held.remove(id).unwrap_or_default());
    }
    let declared = drawn.declared.iter().chain(&merged.declared);
    let record = SceneRecord {
        declared: described(&pages.pages, declared),
        entities,
        pages: pages.pages,
        imprints: Vec::new(),
    };
    (record, undone)
}

/// Returns `children` with those of `order` in that order, one not `known` right after the one
/// before it; the others stay where they are.
fn in_order(
    children: &[PersistentId],
    order: &[PersistentId],
    known: &HashSet<PersistentId>,
) -> Vec<PersistentId> {
    let ordered: HashSet<&PersistentId> = order.iter().collect();
    let mut next = order.iter().copied();
    let mut placed = Vec::with_capacity(children.len());
    for child in children {
        if !ordered.contains(child) {
            placed.push(*child);
        } else if known.contains(child) {
            // The place of one the game had: the next one it had goes there, the new ones first.
            for one in next.by_ref() {
                placed.push(one);
                if known.contains(&one) {
                    break;
                }
            }
        }
    }
    placed.extend(next);
    placed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecs::{Name, World};
    use crate::scene::capture_world;
    use crate::scene::zone::kept;

    fn id(n: u64) -> PersistentId {
        PersistentId::authored(n)
    }

    /// Returns a record of `entities`, in that order, each with the one it hangs from.
    fn record(entities: &[(u64, Option<u64>)]) -> SceneRecord {
        let mut world = World::new();
        for (n, _) in entities {
            let entity = world.spawn(Name::new(format!("{n}")));
            world.set_persistent_id(entity, id(*n));
        }
        for (n, parent) in entities {
            let [one, parent] = [Some(*n), *parent].map(|n| world.entity_with_id(id(n?)));
            assert!(world.set_parent(one.expect("spawned"), parent));
        }
        capture_world(&world).expect("captures")
    }

    fn parent(record: &SceneRecord, n: u64) -> Option<PersistentId> {
        parent_in(&owned(components_of(record).get(&id(n))?))
    }

    /// Returns those that hang from `n`, in order.
    fn beneath(record: &SceneRecord, n: u64) -> Vec<PersistentId> {
        let entities = record.entities.iter().copied();
        let held = components_of(record);
        entities
            .filter(|one| parent_in(&owned(&held[one])) == Some(id(n)))
            .collect()
    }

    /// **The order is the merge's, each of the game's own keeps its place**, and a new one goes
    /// right after the one before it.
    #[test]
    fn those_merged_are_in_order_around_the_games_own() {
        let under = |all: &[u64]| {
            let hung = all.iter().map(|n| (*n, Some(1)));
            record(&[(1, None)].into_iter().chain(hung).collect::<Vec<_>>())
        };

        let (record, undone) = rejoined(&under(&[2, 90, 3, 91]), &under(&[3, 4, 2, 5]));

        assert_eq!(undone, []);
        assert_eq!(beneath(&record, 1), [3, 90, 4, 2, 91, 5].map(id));
    }

    /// **A move of the merge's that closes a loop through one it does not hold is undone**, and
    /// said; another move stands.
    #[test]
    fn a_move_that_closes_a_loop_is_undone() {
        let drawn = record(&[(1, None), (90, Some(1)), (2, Some(90)), (3, None)]);
        let mut merged = record(&[(2, None), (1, Some(2)), (3, Some(2))]);
        // As the game has it: it hangs from the one the merge does not hold.
        let own = kept(&drawn, |one| one == id(2));
        merged.pages = kept(&merged, |one| one != id(2)).pages;
        merged.pages.extend(own.pages);

        let (record, undone) = rejoined(&drawn, &merged);

        assert_eq!(undone, [id(1)]);
        let parents = [1, 2, 3, 90].map(|n| parent(&record, n));
        assert_eq!(parents, [None, Some(id(90)), Some(id(2)), Some(id(1))]);
        assert_eq!(record.entities.len(), 4);
    }
}
