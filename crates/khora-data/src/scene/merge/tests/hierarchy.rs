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

//! Who hangs from whom, and in what order, once two sides moved entities.

use super::*;
use crate::scene::sheet::tests::ordered;
use MergeConflictKind::{BothChanged, Loop};

/// Four entities hung from a floor, and a yard.
fn base() -> SceneRecord {
    level(|world| {
        let floor = place(world, 1, Name::new("floor"));
        for (n, name) in [(2, "box"), (3, "lid"), (4, "jar"), (5, "cap")] {
            let part = place(world, n, Name::new(name));
            assert!(world.set_parent(part, Some(floor)));
        }
        place(world, 6, Name::new("yard"));
    })
}

#[test]
fn an_entity_moved_on_one_side_hangs_there() {
    for parent in [None, Some(6), Some(3)] {
        assert_both_kept(&base(), &hang(2, parent), &rename(2, "crate"));
    }
    assert_both_kept(&base(), &hang(2, Some(6)), &hang(5, Some(4)));
}

/// Having no parent is a place like another.
#[test]
fn two_moves_of_one_entity_keep_ours() {
    let base = base();
    let places = [Some(6), Some(3), None];
    for ours_in in places {
        for theirs_in in places.into_iter().filter(|place| *place != ours_in) {
            let [ours, theirs] = [ours_in, theirs_in].map(|to| after(&base, &[&hang(2, to)]));
            let merge = merged(&base, &ours, &theirs);
            assert_eq!(
                merge.conflicts,
                [conflict(2, "box", "Parent", "", BothChanged)],
                "{ours_in:?} here, {theirs_in:?} there"
            );
            assert_same_world(&merge.record, &ours);
        }
    }
}

#[test]
fn two_moves_that_close_a_loop_keep_ours() {
    let base = base();
    let boxed = after(&base, &[&hang(2, Some(3)), &rename(4, "vase")]);
    let covered = after(&base, &[&hang(3, Some(2)), &rename(5, "cork")]);
    for (ours, theirs, [stays, back], name) in [
        (&boxed, &covered, [2, 3], "lid"),
        (&covered, &boxed, [3, 2], "box"),
    ] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(merge.conflicts, [conflict(back, name, "Parent", "", Loop)]);
        assert_eq!(parent_of(&merge.record, stays), Some(back));
        assert_eq!(parent_of(&merge.record, back), Some(1), "as in the base");
        assert_eq!(held(&merge.record, 4), Some(Name::new("vase")));
        assert_eq!(held(&merge.record, 5), Some(Name::new("cork")));
        assert_eq!(merge.record.entities.len(), base.entities.len());
    }
}

/// Two moves on each side make one loop of four: a single one of theirs opens it.
#[test]
fn a_loop_of_many_moves_is_opened_by_undoing_one() {
    let base = base();
    let one = after(&base, &[&hang(2, Some(3)), &hang(4, Some(5))]);
    let other = after(&base, &[&hang(3, Some(4)), &hang(5, Some(2))]);
    let of_one = [(2, 3), (4, 5)];
    let of_other = [(3, 4), (5, 2)];
    for (ours, theirs, here, there) in [
        (&one, &other, of_one, of_other),
        (&other, &one, of_other, of_one),
    ] {
        let merge = merged(&base, ours, theirs);
        for (child, parent) in here {
            assert_eq!(parent_of(&merge.record, child), Some(parent));
        }
        let [undone] = merge.conflicts.as_slice() else {
            panic!("one move undone, not {:?}", merge.conflicts);
        };
        assert_eq!(undone.kind, Loop);
        let now = there.map(|(child, _)| parent_of(&merge.record, child));
        let expected = there.map(|(child, parent)| {
            let back = undone.entity == id(child);
            Some(if back { 1 } else { parent })
        });
        assert_eq!(now, expected);
        assert!(now.contains(&Some(1)), "{undone:?} is no move of theirs");
    }
}

/// Two moves apart in one list of children are both made, whoever merges.
#[test]
fn two_reorderings_apart_are_both_kept() {
    // The first two swapped, and the last two: those between stand still for both.
    let grown = [make(7, "cup", Some(1)), make(8, "bowl", Some(1))];
    let base = after(&base(), &[&grown[0], &grown[1]]);
    let ours = ordered(&base, Some(1), &[3, 2, 4, 5, 7, 8]);
    let theirs = ordered(&base, Some(1), &[2, 3, 4, 5, 8, 7]);
    for (ours, theirs) in [(&ours, &theirs), (&theirs, &ours)] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(merge.conflicts, []);
        assert_eq!(order_under(&merge.record, Some(1)), [3, 2, 4, 5, 8, 7]);
        assert_eq!(order_under(&merge.record, None), [1, 6]);
    }
}

/// The two orders cannot both stand: one is taken, the same whoever merges, and nothing is said.
#[test]
fn an_order_both_changed_is_no_conflict() {
    let base = base();
    let pairs = [
        ([5, 4, 3, 2], [3, 4, 5, 2]),
        ([5, 2, 3, 4], [3, 4, 5, 2]),
        ([4, 2, 3, 5], [2, 4, 3, 5]),
    ];
    for (one, other) in pairs {
        let [ours, theirs] = [one, other].map(|order| ordered(&base, Some(1), &order));
        let [here, there] = [merged(&base, &ours, &theirs), merged(&base, &theirs, &ours)];
        for merge in [&here, &there] {
            assert_eq!(merge.conflicts, []);
            let mut children = order_under(&merge.record, Some(1));
            children.sort_unstable();
            assert_eq!(children, [2, 3, 4, 5], "a child lost or doubled");
        }
        assert!(
            bytes(&here.record) == bytes(&there.record),
            "{one:?} and {other:?}: two orders, by who merges"
        );
    }
}

/// An order one side gave holds among the children it knew, whatever the other added.
#[test]
fn a_reordering_stands_beside_an_addition() {
    let base = base();
    let turned = ordered(&base, Some(1), &[5, 2, 3, 4]);
    let grown = after(&base, &[&make(9, "new", Some(1))]);
    let [here, there] = [
        merged(&base, &turned, &grown),
        merged(&base, &grown, &turned),
    ];
    for merge in [&here, &there] {
        assert_eq!(merge.conflicts, []);
        let mut children = order_under(&merge.record, Some(1));
        assert!(children.contains(&9), "{children:?}");
        children.retain(|child| *child != 9);
        assert_eq!(children, [5, 2, 3, 4]);
    }
    assert!(
        bytes(&here.record) == bytes(&there.record),
        "two files, by who merges"
    );
}
