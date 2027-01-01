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

//! Lists of entities, lists kept whole, and lists too long to merge.

use super::*;

/// A field that says so, or that is whole, is the player's; the one beside it is merged.
#[test]
fn a_list_declared_kept_or_whole_is_not_merged() {
    let of = |names: &[&str]| SheetBag {
        kept: owned(names),
        whole: owned(names),
        ..named(names)
    };
    let (held, report) = merged(
        of(&["sword"]),
        of(&["sword", "bow"]),
        of(&["sword", "shield"]),
    );
    assert_eq!(held.names, ["sword", "shield", "bow"]);
    assert_eq!(held.kept, ["sword", "bow"]);
    assert_eq!(held.whole, ["sword", "bow"]);
    let mut told: Vec<&str> = report.iter().map(|entry| entry.path.as_str()).collect();
    told.sort_unstable();
    assert_eq!(told, ["kept", "whole"]);
}

/// The player befriends one it made, the patch one of its own, put first.
#[test]
fn a_list_of_entities_is_merged_by_who_they_are() {
    let befriend = |world: &mut World, friends: &[u64]| {
        let friends = friends.iter().map(|n| at(world, *n)).collect();
        let bag = SheetBag {
            friends,
            ..SheetBag::default()
        };
        let holder = at(world, 1);
        assert!(world.set_component(holder, bag));
    };
    let was = level(|world| {
        place(world, 1, SheetBag::default());
        for n in [2, 3] {
            place(world, n, crate::ecs::Transform::identity());
        }
        befriend(world, &[2, 3]);
    });
    let with_one_more = |n: u64, friends: &[u64]| {
        edited(&was, |world| {
            place(world, n, crate::ecs::Transform::identity());
            befriend(world, friends);
        })
    };
    let (merged, report) = laid(
        &was,
        &with_one_more(9, &[2, 3, 9]),
        &with_one_more(5, &[5, 2, 3]),
    );

    assert_eq!(report, []);
    let world = opened(&merged);
    let bag = world.get::<SheetBag>(at(&world, 1)).expect("it holds one");
    let friends = bag
        .friends
        .iter()
        .map(|friend| world.persistent_id(*friend));
    let expected = [5, 2, 3, 9].map(|n| Some(id(n)));
    assert!(friends.eq(expected), "{:?}", bag.friends);
}

/// Past 512 elements a list is one value, and its former version is not in the sheet.
#[test]
fn a_list_too_long_is_one_value() {
    let of = |len: i32, first: i32, last: i32| {
        let mut ammo: Vec<i32> = (0..len).collect();
        ammo[0] = first;
        ammo[len as usize - 1] = last;
        bag_level(loaded_with(&ammo))
    };
    for (len, is_merged) in [(512, true), (513, false)] {
        let (was, now) = (of(len, 0, len - 1), of(len, -1, len - 1));
        let sheet = Sheet::between(&was, &now);
        assert_eq!(!only_trait(&sheet).was.is_empty(), is_merged, "{len}");

        let (merged, report) = sheet.over(&of(len, 0, -2));

        let last = if is_merged { -2 } else { len - 1 };
        assert_same_world(&merged, &of(len, -1, last));
        let told = entry(1, "SheetBag", "ammo", ReportKind::BothChanged);
        let told: &[ReportEntry] = if is_merged { &[] } else { &[told] };
        assert_eq!(report, told, "{len}");
    }
}
