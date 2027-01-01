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

//! What holds for any list and any two edits of it, checked over random ones.

use std::collections::HashMap;

use super::*;
use crate::scene::sheet::tests::laws::for_each_case;
use crate::tests::rng::Rng;

/// Which side edits a list: each names what it adds apart.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::scene) enum Author {
    Player,
    Level,
}

/// A list of up to six items, each of its own name.
pub(in crate::scene) fn random_items(rng: &mut Rng) -> Vec<SheetItem> {
    (0..rng.below(7)).map(|n| item(&format!("{n}"))).collect()
}

/// `items` once `author` changed some, removed some and added some of its own, none moved.
pub(in crate::scene) fn random_edit(
    rng: &mut Rng,
    items: &[SheetItem],
    author: Author,
) -> Vec<SheetItem> {
    let kept: Vec<_> = items.iter().filter(|_| rng.below(5) > 0).cloned().collect();
    let mut edited = random_changes(rng, &kept, author);
    for n in 0..rng.below(4) {
        let name = match author {
            Author::Player => format!("player's {n}"),
            Author::Level => format!("level's {n}"),
        };
        edited.insert(rng.below(edited.len() + 1), item(&name));
    }
    edited
}

/// `items` with some changed: the wear by either side, the damage by the level alone.
fn random_changes(rng: &mut Rng, items: &[SheetItem], author: Author) -> Vec<SheetItem> {
    let mut changed = items.to_vec();
    for item in &mut changed {
        match rng.below(6) {
            // Few values, so both sides often choose the same.
            0 => item.wear = 1 + rng.below(3) as i32,
            1 | 2 if author == Author::Level => item.damage = 9,
            _ => {}
        }
    }
    changed
}

/// `items` in another order.
fn shuffled(rng: &mut Rng, items: &[SheetItem]) -> Vec<SheetItem> {
    let mut left = items.to_vec();
    let mut shuffled = Vec::with_capacity(left.len());
    while !left.is_empty() {
        shuffled.push(left.swap_remove(rng.below(left.len())));
    }
    shuffled
}

/// The value a merge keeps of one both sides hold, and whether they disagree on it.
fn settled(was: i32, held: i32, today: i32) -> (i32, bool) {
    if held == was {
        (today, false)
    } else {
        (held, today != was && today != held)
    }
}

/// What a list is to hold, in no order, once `held` and `today` are merged from `was`, and
/// whether the two disagree: `held` is the side that wins.
pub(in crate::scene) fn expected(
    was: &[SheetItem],
    held: &[SheetItem],
    today: &[SheetItem],
) -> (Vec<SheetItem>, bool) {
    let by_name = |items: &[SheetItem]| -> HashMap<String, SheetItem> {
        let named = items.iter().map(|item| (item.name.clone(), item.clone()));
        named.collect()
    };
    let [of_was, of_held, of_today] = [was, held, today].map(by_name);
    let mut kept = Vec::new();
    let mut disagree = false;
    for (name, was) in &of_was {
        match (of_held.get(name), of_today.get(name)) {
            (Some(held), Some(today)) => {
                let (wear, on_wear) = settled(was.wear, held.wear, today.wear);
                let (damage, on_damage) = settled(was.damage, held.damage, today.damage);
                disagree |= on_wear || on_damage;
                kept.push(SheetItem {
                    wear,
                    damage,
                    ..was.clone()
                });
            }
            (Some(held), None) if held != was => {
                disagree = true;
                kept.push(held.clone());
            }
            (None, Some(today)) => disagree |= today != was,
            _ => {}
        }
    }
    let added = held.iter().chain(today);
    kept.extend(added.filter(|one| !of_was.contains_key(&one.name)).cloned());
    (kept, disagree)
}

/// Asserts `merged` holds each of `expected` once, and no other.
#[track_caller]
pub(in crate::scene) fn assert_holds(merged: &[SheetItem], expected: &[SheetItem]) {
    let sorted = |items: &[SheetItem]| {
        let mut items = items.to_vec();
        items.sort_by(|a, b| a.name.cmp(&b.name));
        items
    };
    assert_eq!(sorted(merged), sorted(expected));
}

/// Asserts what `merged` took of `side` stands in the order `side` has it.
#[track_caller]
pub(in crate::scene) fn assert_in_the_order_of(side: &[SheetItem], merged: &[SheetItem]) {
    let common = |items: &[SheetItem], other: &[SheetItem]| -> Vec<String> {
        let names = items.iter().map(|item| item.name.clone());
        let is_common = |name: &String| other.iter().any(|one| one.name == *name);
        names.filter(is_common).collect()
    };
    assert_eq!(common(merged, side), common(side, merged), "{merged:?}");
}

/// Nothing is lost nor doubled, and what nobody moved keeps the order both sides give it.
#[test]
fn a_merged_list_holds_what_the_rules_say() {
    for_each_case(|rng| {
        let was = random_items(rng);
        let now = random_edit(rng, &was, Author::Player);
        let today = random_edit(rng, &was, Author::Level);
        let (of_list, disagree) = expected(&was, &now, &today);

        let (held, report) = merged(bag(&was), bag(&now), bag(&today));

        assert_holds(&held.items, &of_list);
        assert_in_the_order_of(&now, &held.items);
        assert_in_the_order_of(&today, &held.items);
        assert_eq!(!report.is_empty(), disagree, "{report:?}");
        for told in &report {
            assert_disagrees(told, "SheetBag", "items");
        }
    });
}

/// Both sides put the same items in an order of their own, and changed some.
#[test]
fn a_list_both_sides_shuffled_loses_nothing() {
    for_each_case(|rng| {
        let was = random_items(rng);
        let [now, today] = [Author::Player, Author::Level].map(|author| {
            let changed = random_changes(rng, &was, author);
            shuffled(rng, &changed)
        });
        let (held, _) = merged(bag(&was), bag(&now), bag(&today));
        assert_holds(&held.items, &expected(&was, &now, &today).0);
    });
}

/// Numbers of a small range, so many are equal: no rule may tell them apart by chance.
#[test]
fn a_list_one_side_alone_changed_is_as_that_side_has_it() {
    let random_ammo = |rng: &mut Rng| {
        let ammo: Vec<i32> = (0..rng.below(7)).map(|_| rng.below(3) as i32).collect();
        loaded_with(&ammo)
    };
    for_each_case(|rng| {
        let [was, now, today] = [(); 3].map(|()| bag_level(random_ammo(rng)));
        for (now, today, one) in [(&now, &was, &now), (&was, &today, &today)] {
            let (merged, report) = laid(&was, now, today);
            assert_same_world(&merged, one);
            assert_eq!(report, []);
        }

        // So a merge, once saved over the level it was laid on, comes back as it is.
        let (merged, _) = laid(&was, &now, &today);
        let (again, report) = laid(&today, &merged, &today);
        assert_same_world(&again, &merged);
        assert_eq!(report, []);
    });
}
