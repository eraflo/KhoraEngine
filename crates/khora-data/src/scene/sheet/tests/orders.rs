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

fn placed(child: u64, after: Option<u64>) -> Placed {
    Placed {
        child: id(child),
        after: after.map(id),
    }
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

    for (now, after) in [(&last, 1000), (&middle, 500)] {
        let sheet = Sheet::between(&below, now);
        assert_eq!(
            sheet.orders,
            [ChildOrder {
                parent: None,
                placed: vec![placed(5000, Some(after))],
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

#[test]
fn a_child_whose_sibling_is_gone_is_last() {
    let below = family();
    let now = ordered(
        &grown(&grown(&below, 8, 1), 9, 1),
        Some(1),
        &[2, 3, 8, 9, 4, 5],
    );
    let today = edited(&below, |world| {
        let entity = at(world, 3);
        assert_eq!(world.despawn_subtree(entity), 1);
    });
    let (merged, report) = laid(&below, &now, &today);
    // 8 followed 3, which is gone; 9 still follows 8.
    assert_eq!(order_under(&merged, Some(1)), [2, 4, 5, 8, 9]);
    assert_eq!(report, []);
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
