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

//! Entities one side of a merge erased or made, and what the other did there meanwhile.

use super::*;
use MergeConflictKind::{BothChanged, ErasedByOurs, ErasedByTheirs};

/// A house with a room holding a table and a lamp, a shed beside the room, and a garden.
fn base() -> SceneRecord {
    let named = |name| {
        (
            Name::new(name),
            Transform::identity(),
            MergePurse::default(),
        )
    };
    level(|world| {
        let house = place(world, 1, named("house"));
        let room = place(world, 2, named("room"));
        let table = place(world, 3, named("table"));
        let lamp = place(world, 4, named("lamp"));
        place(world, 5, named("garden"));
        let shed = place(world, 6, named("shed"));
        for (child, parent) in [(room, house), (shed, house), (table, room), (lamp, room)] {
            assert!(world.set_parent(child, Some(parent)));
        }
    })
}

/// An edit of the coins in entity `n`'s purse.
fn coins(n: u64, coins: i64) -> Edit {
    change(n, move |held: &mut MergePurse| held.coins = coins)
}

/// Asserts what `change` made in the room `erased` erased is kept whole, whoever merges,
/// and told once, on the topmost entity erased.
#[track_caller]
fn assert_room_kept(what: &str, erased: &Edit, change: &Edit, name: &str) {
    let base = base();
    let [without, changed] = [erased, change].map(|edit| after(&base, &[edit]));
    // The rest of what the eraser did stands too.
    let elsewhere = coins(6, 3);
    let without = after(&without, &[&elsewhere]);
    let kept = after(&changed, &[&elsewhere]);
    for (ours, theirs, kind) in [
        (&without, &changed, ErasedByOurs),
        (&changed, &without, ErasedByTheirs),
    ] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(
            merge.conflicts,
            [conflict(2, name, "", "", kind)],
            "{what}, {kind:?}"
        );
        assert_same_world(&merge.record, &kept);
    }
}

#[test]
fn erased_here_and_changed_there_is_kept() {
    let gone = erase(2);
    let changes = [
        ("a value of the room", coins(2, 9), "room"),
        ("its name", rename(2, "hall"), "hall"),
        ("a value deep in it", coins(3, 9), "room"),
        ("a component given", give(4, MergeLife::default()), "room"),
        ("a component taken off", take_off::<Transform>(4), "room"),
        ("a part moved in it", hang(4, Some(3)), "room"),
        ("a part moved out of it", hang(3, Some(5)), "room"),
        ("the room moved", hang(2, Some(5)), "room"),
        ("an entity hung in it", hang(5, Some(3)), "room"),
        ("an entity made in it", make(9, "cup", Some(3)), "room"),
    ];
    for (what, change, name) in &changes {
        assert_room_kept(what, &gone, change, name);
    }
}

#[test]
fn erased_here_and_left_alone_there_is_gone() {
    let base = base();
    for elsewhere in [coins(1, 9), hang(5, Some(6)), make(9, "gate", Some(1))] {
        assert_both_kept(&base, &erase(2), &elsewhere);
    }
    // Both erased it, or one a part of what the other did.
    assert_both_kept(&base, &erase(6), &erase(2));
    let [room, table] = [2, 3].map(|n| after(&base, &[&erase(n)]));
    for (ours, theirs) in [(&room, &table), (&table, &room)] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(merge.conflicts, []);
        assert_same_world(&merge.record, &room);
    }
}

/// The order of the parts says nothing of them.
#[test]
fn a_reordering_does_not_keep_what_the_other_side_erased() {
    let base = base();
    // Hung again, the table comes after the lamp, and the room after the shed.
    let last = |n, parent| all(vec![hang(n, None), hang(n, Some(parent))]);
    let reordered = after(&base, &[&last(3, 2), &last(2, 1)]);
    assert_eq!(order_under(&reordered, Some(2)), [4, 3]);
    let without = after(&base, &[&erase(2)]);
    for (ours, theirs) in [(&without, &reordered), (&reordered, &without)] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(merge.conflicts, []);
        assert_same_world(&merge.record, &without);
    }
}

/// Two entities erased apart are two answers: one is kept, the other goes.
#[test]
fn only_what_was_erased_with_the_change_is_kept() {
    let base = base();
    let without = after(&base, &[&erase(2), &erase(5)]);
    let changed = after(&base, &[&coins(5, 9)]);
    let kept = after(&base, &[&erase(2), &coins(5, 9)]);
    for (ours, theirs, kind) in [
        (&without, &changed, ErasedByOurs),
        (&changed, &without, ErasedByTheirs),
    ] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(merge.conflicts, [conflict(5, "garden", "", "", kind)]);
        assert_same_world(&merge.record, &kept);
    }
}

/// The lamp was moved out before the room was erased: only the room and the table come back.
#[test]
fn what_was_moved_out_before_an_erasure_stays_out() {
    let base = base();
    let without = after(&base, &[&hang(4, Some(1)), &erase(2)]);
    let changed = after(&base, &[&coins(3, 9)]);
    for (ours, theirs, kind) in [
        (&without, &changed, ErasedByOurs),
        (&changed, &without, ErasedByTheirs),
    ] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(merge.conflicts, [conflict(2, "room", "", "", kind)]);
        assert_eq!(merge.record.entities.len(), base.entities.len());
        let parents = [2, 3, 4].map(|n| parent_of(&merge.record, n));
        assert_eq!(parents, [Some(1), Some(2), Some(1)]);
        let purse = held::<MergePurse>(&merge.record, 3).expect("a purse");
        assert_eq!(purse.coins, 9);
    }
}

#[test]
fn both_add_an_entity_at_the_end() {
    let base = base();
    for parent in [None, Some(1)] {
        let [ours, theirs] =
            [(8, "well"), (9, "gate")].map(|(n, name)| after(&base, &[&make(n, name, parent)]));
        let [here, there] = [merged(&base, &ours, &theirs), merged(&base, &theirs, &ours)];
        for merge in [&here, &there] {
            assert_eq!(merge.conflicts, []);
            let mut order = order_under(&merge.record, parent);
            let mut added = order.split_off(order.len() - 2);
            added.sort_unstable();
            assert_eq!(added, [8, 9]);
            assert_eq!(order, order_under(&base, parent));
            assert_eq!(held(&merge.record, 8), Some(Name::new("well")));
            assert_eq!(held(&merge.record, 9), Some(Name::new("gate")));
        }
        assert!(
            bytes(&here.record) == bytes(&there.record),
            "two files, by who merges"
        );
    }
}

/// The same entity in both, which the base never had: what each gave it alone is kept.
#[test]
fn an_entity_both_made_is_merged_component_by_component() {
    let base = base();
    let made = |name, gift| all(vec![make(9, name, None), gift]);
    let ours = after(&base, &[&made("well", give(9, Transform::identity()))]);
    let theirs = after(&base, &[&made("gate", give(9, MergePurse::default()))]);
    for (ours, theirs, name) in [(&ours, &theirs, "well"), (&theirs, &ours, "gate")] {
        let merge = merged(&base, ours, theirs);
        assert_eq!(
            merge.conflicts,
            [conflict(9, name, "Name", "", BothChanged)]
        );
        let both = after(
            &base,
            &[
                &made(name, give(9, Transform::identity())),
                &give(9, MergePurse::default()),
            ],
        );
        assert_same_world(&merge.record, &both);
    }
}

/// Naming an entity from elsewhere does not change it: it goes, and the scene still opens.
#[test]
fn a_reference_to_what_the_other_side_erased_still_opens() {
    let base = after(&base(), &[&give(1, fixtures::MergeFriend::default())]);
    let without = after(&base, &[&erase(5)]);
    let named: Edit = Box::new(|world| {
        let friend = Some(at(world, 5));
        let house = at(world, 1);
        assert!(world.set_component(house, fixtures::MergeFriend { friend }));
    });
    let named = after(&base, &[&named]);
    for (ours, theirs) in [(&without, &named), (&named, &without)] {
        let merge = merged(&base, ours, theirs);
        assert!(!merge.record.entities.contains(&id(5)));
        assert_eq!(opened(&merge.record).iter_entities().count(), 5);
    }
}
