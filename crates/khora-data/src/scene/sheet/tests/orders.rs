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

//! The order of siblings, written as the places of those that moved.

use super::*;
use crate::ecs::Transform;
use crate::scene::sheet::{ChildOrder, Placed};
use crate::tests::rng::Rng;

/// Root 1 with the children 2 to 5.
fn family() -> SceneRecord {
    level(|world| {
        place(world, 1, Transform::identity());
        for n in 2..=5 {
            hang(world, n, 1);
        }
    })
}

/// Spawns entity `n` as the last child of `under`.
fn hang(world: &mut World, n: u64, under: u64) {
    let child = place(world, n, Transform::identity());
    let parent = at(world, under);
    assert!(world.set_parent(child, Some(parent)));
}

/// `record` with entity `n` made as the last child of `under`.
fn grown(record: &SceneRecord, n: u64, under: u64) -> SceneRecord {
    edited(record, |world| hang(world, n, under))
}

/// The place of `child`, the first of its parent's or among those put after another placed one.
fn placed(child: u64, after: Option<u64>) -> Placed {
    Placed {
        child: id(child),
        after: after.map(id),
        before: None,
    }
}

/// The place of `child` between two siblings that are not placed.
fn between(after: u64, child: u64, before: u64) -> Placed {
    Placed {
        before: Some(id(before)),
        ..placed(child, Some(after))
    }
}

/// `record` once its author took the entities `gone` out, each with its own children.
fn without(record: &SceneRecord, gone: &[u64]) -> SceneRecord {
    edited(record, |world| {
        for n in gone {
            let entity = at(world, *n);
            assert_eq!(world.despawn_subtree(entity), 1);
        }
    })
}

/// What `now` made of the children of 1 in `below`, over the level without `gone`.
fn merged_without(below: &SceneRecord, now: &SceneRecord, gone: &[u64]) -> Vec<u64> {
    let (merged, report) = laid(below, now, &without(below, gone));
    assert_eq!(report, [], "a place is never worth a word");
    order_under(&merged, Some(1))
}

#[test]
fn siblings_keep_the_players_order_and_take_the_levels_new_ones() {
    let below = family();
    let now = ordered(&below, Some(1), &[4, 2, 3, 5]);
    let sheet = Sheet::between(&below, &now);
    assert_eq!(
        sheet.orders,
        [ChildOrder {
            parent: Some(id(1)),
            placed: vec![placed(4, None)],
        }]
    );
    assert_eq!(sheet.traits, [], "a place is no value of the child's");
    assert_same_world(&sheet.over(&below).0, &now);

    let today = ordered(&grown(&below, 6, 1), Some(1), &[2, 3, 6, 4, 5]);
    let (merged, report) = sheet.over(&today);
    assert_eq!(order_under(&merged, Some(1)), [4, 2, 3, 6, 5]);
    assert_eq!(report, []);
}

/// Whatever the shuffle, the children in the longest run left alone are not written.
#[test]
fn only_the_children_that_moved_are_placed() {
    let below = family();
    for (now, moved) in [
        ([2, 3, 4, 5], 0),
        ([5, 2, 3, 4], 1),
        ([3, 4, 5, 2], 1),
        ([3, 2, 5, 4], 2),
        ([5, 4, 3, 2], 3),
    ] {
        let now = ordered(&below, Some(1), &now);
        let sheet = Sheet::between(&below, &now);
        let written: usize = sheet.orders.iter().map(|order| order.placed.len()).sum();
        assert_eq!(written, moved, "{:?}", sheet.orders);
        assert_eq!(sheet.orders.is_empty(), moved == 0, "{:?}", sheet.orders);
        assert_same_world(&sheet.over(&below).0, &now);
    }
}

/// One root more in a level of a thousand is one place, wherever it goes; one
/// less is none.
#[test]
fn one_new_child_is_one_entry() {
    let below = level(|world| {
        for n in 1..=1000 {
            place(world, n, Transform::identity());
        }
    });
    let last = edited(&below, |world| {
        place(world, 5000, Transform::identity());
    });
    let mut middle = order_under(&below, None);
    middle.insert(500, 5000);
    let middle = ordered(&last, None, &middle);

    let places = [placed(5000, Some(1000)), between(500, 5000, 501)];
    for (now, place) in [&last, &middle].into_iter().zip(places) {
        let sheet = Sheet::between(&below, now);
        assert_eq!(
            sheet.orders,
            [ChildOrder {
                parent: None,
                placed: vec![place],
            }]
        );
        assert_same_world(&sheet.over(&below).0, now);
    }

    let fewer = edited(&below, |world| {
        let entity = at(world, 500);
        assert!(world.despawn(entity));
    });
    assert_eq!(Sheet::between(&below, &fewer).orders, []);
}

/// A child the game put after one the level lost is found by the sibling it came before.
#[test]
fn a_child_whose_sibling_is_gone_stays_before_the_next() {
    let below = family();
    let made = grown(&grown(&below, 8, 1), 9, 1);
    let now = ordered(&made, Some(1), &[2, 3, 8, 9, 4, 5]);
    assert_eq!(
        Sheet::between(&below, &now).orders,
        [ChildOrder {
            parent: Some(id(1)),
            placed: vec![between(3, 8, 4), placed(9, Some(8))],
        }]
    );
    // 8 followed 3, which is gone, and came before 4; 9 still follows 8.
    assert_eq!(merged_without(&below, &now, &[3]), [2, 8, 9, 4, 5]);
}

/// With nothing around it left, or nothing after it to begin with, a child is last.
#[test]
fn a_child_with_no_neighbour_left_is_last() {
    let below = family();
    let made = grown(&grown(&below, 8, 1), 9, 1);
    let now = ordered(&made, Some(1), &[2, 3, 8, 9, 4, 5]);
    assert_eq!(merged_without(&below, &now, &[3, 4]), [2, 5, 8, 9]);

    let now = ordered(&made, Some(1), &[2, 3, 4, 5, 8, 9]);
    assert_eq!(merged_without(&below, &now, &[5]), [2, 3, 4, 8, 9]);
}

/// The first of a row the game placed is gone as well: those after it stand where it would.
#[test]
fn a_row_whose_first_child_is_gone_keeps_its_place() {
    let below = family();
    let made = grown(&grown(&below, 8, 1), 9, 1);
    // The game moved 5 up, and made 8 and 9 behind it.
    let now = ordered(&made, Some(1), &[2, 5, 8, 9, 3, 4]);
    let sheet = Sheet::between(&below, &now);
    let row = vec![between(2, 5, 3), placed(8, Some(5)), placed(9, Some(8))];
    assert_eq!(sheet.orders[0].placed, row);

    assert_eq!(merged_without(&below, &now, &[5]), [2, 8, 9, 3, 4]);
    assert_eq!(merged_without(&below, &now, &[2, 5]), [8, 9, 3, 4]);
    assert_eq!(merged_without(&below, &now, &[2, 5, 3]), [4, 8, 9]);
}

/// A child the game put first stays first, whatever the level lost behind it.
#[test]
fn a_child_put_first_stays_first() {
    let below = family();
    let now = ordered(&grown(&below, 8, 1), Some(1), &[8, 2, 3, 4, 5]);
    assert_eq!(merged_without(&below, &now, &[2]), [8, 3, 4, 5]);
    assert_eq!(merged_without(&below, &now, &[2, 3, 4, 5]), [8]);
}

/// The children 2 to 9 of a level as a random game left them: some moved, some
/// taken away, some made.
fn random_children(rng: &mut Rng) -> Vec<u64> {
    let mut children: Vec<u64> = (2..=9).filter(|_| rng.below(6) > 0).collect();
    children.extend(20..20 + rng.below(4) as u64);
    for _ in 0..rng.below(8) {
        let (from, to) = (rng.below(children.len()), rng.below(children.len()));
        let child = children.remove(from);
        children.insert(to, child);
    }
    children
}

/// Over the level it was made of, a game's order comes back whole; over one
/// that lost any single child, it is the same without that child.
#[test]
fn an_order_is_the_players_whatever_child_the_level_lost() {
    let below = level(|world| {
        place(world, 1, Transform::identity());
        for n in 2..=9 {
            hang(world, n, 1);
        }
    });
    for seed in 1..=150 {
        let children = random_children(&mut Rng::new(seed));
        let now = edited(&below, |world| {
            for n in (2..=9).filter(|n| !children.contains(n)) {
                let entity = at(world, n);
                assert_eq!(world.despawn_subtree(entity), 1);
            }
            for n in children.iter().filter(|n| **n >= 20) {
                hang(world, *n, 1);
            }
        });
        let now = ordered(&now, Some(1), &children);
        assert_eq!(merged_without(&below, &now, &[]), children, "seed {seed}");
        for gone in 2..=9 {
            let left: Vec<u64> = children.iter().copied().filter(|n| *n != gone).collect();
            let sheet = Sheet::between(&below, &now);
            let (merged, _) = sheet.over(&without(&below, &[gone]));
            let merged = order_under(&merged, Some(1));
            assert_eq!(merged, left, "seed {seed}, {children:?} without {gone}");
        }
    }
}

/// A child given another parent is placed there, and leaves no place behind.
#[test]
fn a_child_moved_to_another_parent_is_placed_there() {
    let below = grown(&family(), 6, 5);
    let now = edited(&below, |world| {
        let (child, parent) = (at(world, 2), at(world, 5));
        assert!(world.set_parent(child, Some(parent)));
    });
    let now = ordered(&now, Some(5), &[2, 6]);
    let sheet = Sheet::between(&below, &now);
    assert_eq!(
        sheet.orders,
        [ChildOrder {
            parent: Some(id(5)),
            placed: vec![placed(2, None)],
        }]
    );
    let (merged, report) = sheet.over(&grown(&below, 7, 5));
    assert_eq!(order_under(&merged, Some(1)), [3, 4, 5]);
    assert_eq!(order_under(&merged, Some(5)), [2, 6, 7]);
    assert_eq!(report, []);
}
