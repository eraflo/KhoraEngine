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

//! Lists both sides of a merge changed.

use khora_core::asset::AssetUUID;

use super::imprints::{stamp, with_imprint};
use super::*;
use crate::scene::sheet::tests::laws::for_each_case;
use crate::scene::sheet::tests::lists::laws::{
    assert_holds, assert_in_the_order_of, expected, random_edit, random_items, Author,
};
use crate::scene::sheet::tests::lists::{bag, named, SheetBag};
use crate::scene::{collapse, expand, StampSource};
use MergeConflictKind::BothChanged;

/// A scene whose entity 1 holds `bag`.
fn bagged(bag: SheetBag) -> SceneRecord {
    level(|world| {
        place(world, 1, bag);
    })
}

/// Two branches each added to a list: whoever merges gets the same file.
#[test]
fn a_list_two_branches_changed_is_the_same_whoever_merges() {
    let base = bagged(named(&["sword", "potion"]));
    let one = bagged(named(&["sword", "bow"]));
    let other = bagged(named(&["sword", "shield", "potion"]));
    let [here, there] = [merged(&base, &one, &other), merged(&base, &other, &one)];
    for merge in [&here, &there] {
        assert_eq!(merge.conflicts, []);
        let mut names = held::<SheetBag>(&merge.record, 1)
            .expect("it holds one")
            .names;
        assert_eq!(names.remove(0), "sword");
        names.sort_unstable();
        assert_eq!(names, ["bow", "shield"]);
    }
    assert!(
        bytes(&here.record) == bytes(&there.record),
        "two files, by who merges"
    );
}

/// Where the two disagree, ours is kept and it is told, both ways.
#[test]
fn a_merged_list_holds_what_the_rules_say() {
    for_each_case(|rng| {
        let was = random_items(rng);
        let one = random_edit(rng, &was, Author::Player);
        let other = random_edit(rng, &was, Author::Level);
        let base = bagged(bag(&was));
        let [here, there] = [(&one, &other), (&other, &one)].map(|(ours, theirs)| {
            let merge = merged(&base, &bagged(bag(ours)), &bagged(bag(theirs)));
            let (of_list, disagree) = expected(&was, ours, theirs);
            let held = held::<SheetBag>(&merge.record, 1).expect("it holds one");
            assert_holds(&held.items, &of_list);
            assert_in_the_order_of(ours, &held.items);
            assert_in_the_order_of(theirs, &held.items);
            assert_eq!(!merge.conflicts.is_empty(), disagree);
            for told in &merge.conflicts {
                assert!(told.path.starts_with("items"), "{told}");
                assert_eq!(*told, conflict(1, "", "SheetBag", &told.path, BothChanged));
            }
            merge
        });
        if here.conflicts.is_empty() {
            let [here, there] = [here, there].map(|merge| bytes(&merge.record));
            assert!(here == there, "two files, by who merges");
        }
    });
}

/// The only stamp there is: an entity 1 that holds a bag.
struct OneStamp(SceneRecord);

impl StampSource for OneStamp {
    fn stamp(&self, _: AssetUUID) -> Result<SceneRecord, String> {
        Ok(self.0.clone())
    }
}

/// Two branches changed the list of one imprint, and its stamp was edited since.
#[test]
fn the_lists_of_an_imprint_are_merged_over_its_stamp_of_today() {
    const ROOT: u64 = 20;
    let of = |names| OneStamp(bagged(named(names)));
    let base = with_imprint(SceneRecord::default(), ROOT, stamp("bag"));
    let was = of(&["sword", "potion"]);
    let branch = |names: &'static [&'static str]| {
        let laid = expand(&base, &was).expect("the scene expands");
        let edit = change(ROOT, move |held: &mut SheetBag| *held = named(names));
        collapse(&after(&laid, &[&edit]), &was).expect("the scene collapses")
    };
    let ours = branch(&["sword", "potion", "bow"]);
    let theirs = branch(&["helmet", "sword", "potion"]);

    let merge = merged(&base, &ours, &theirs);

    assert_eq!(merge.conflicts, []);
    let today = of(&["sword", "axe", "potion"]);
    let laid = expand(&merge.record, &today).expect("the scene expands");
    let bag = held::<SheetBag>(&laid, ROOT).expect("it holds one");
    assert_eq!(bag.names, ["helmet", "sword", "axe", "potion", "bow"]);
}
