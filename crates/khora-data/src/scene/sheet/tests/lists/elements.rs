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

//! Which elements a merged list holds, and what each holds.

use super::*;

/// What a belt holds: each kind of thing has fields of its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum SheetTool {
    Blade {
        name: String,
        wear: i32,
        damage: i32,
    },
}

#[derive(Debug, Clone, PartialEq, Default, Component)]
#[component(domain = Spatial)]
struct SheetBelt {
    tools: Vec<SheetTool>,
}

/// The player sold the potion and bought a bow; the patch adds a shield.
#[test]
fn what_each_side_added_and_removed_is_kept() {
    assert_merged(
        named(&["sword", "potion"]),
        named(&["sword", "bow"]),
        named(&["sword", "shield", "potion"]),
        &named(&["sword", "shield", "bow"]),
    );
}

#[test]
fn an_element_keeps_its_change_when_another_is_put_before_it() {
    assert_merged(
        bag(&[item("sword"), item("potion")]),
        bag(&[item("sword"), worn("potion", 5)]),
        bag(&[item("shield"), item("sword"), item("potion")]),
        &bag(&[item("shield"), item("sword"), worn("potion", 5)]),
    );
}

/// The player wore the sword out while the patch made it hit harder.
#[test]
fn an_element_both_changed_is_merged_field_by_field() {
    let hits = |damage, wear| SheetItem {
        damage,
        ..worn("sword", wear)
    };
    assert_merged(
        bag(&[hits(1, 0)]),
        bag(&[hits(1, 5)]),
        bag(&[hits(9, 0)]),
        &bag(&[hits(9, 5)]),
    );

    // The wear both changed is the player's; all else of the patch still comes.
    let was = bag(&[hits(1, 0), item("potion")]);
    let now = bag(&[hits(1, 5), item("potion")]);
    let today = bag(&[hits(9, 7), worn("potion", 2)]);
    let expected = bag(&[hits(9, 5), worn("potion", 2)]);
    assert_told("items", [was, now, today], &expected);
}

#[test]
fn an_element_one_side_removed_comes_back_only_if_the_player_changed_it() {
    let of = |last: &str, bow: Option<SheetItem>| {
        let items = [Some(item("sword")), bow, Some(item("potion"))];
        let last = (!last.is_empty()).then(|| item(last));
        bag(&items.into_iter().flatten().chain(last).collect::<Vec<_>>())
    };
    let (new, old) = (|| Some(item("bow")), || Some(worn("bow", 7)));

    // Untouched by the other side, it is gone, whoever removed it.
    let gone = of("shield", None);
    assert_merged(of("", new()), of("", None), of("shield", new()), &gone);
    assert_merged(of("", new()), of("shield", new()), of("", None), &gone);

    // Changed by the other side, the player's choice stands, and is said.
    let removed = [of("", new()), of("", None), of("", old())];
    assert_told("items", removed, &of("", None));
    let changed = [of("", new()), of("", old()), of("", None)];
    assert_told("items", changed, &of("", old()));
}

/// What each weapon slot has left: a number has no name but its place.
#[test]
fn numbers_are_merged_by_their_place() {
    let was = || loaded_with(&[30, 12, 6]);
    assert_merged(
        was(),
        loaded_with(&[25, 12, 6]),
        loaded_with(&[30, 12, 10]),
        &loaded_with(&[25, 12, 10]),
    );
    // A slot more, past two that moved.
    assert_merged(
        was(),
        loaded_with(&[25, 12, 5]),
        loaded_with(&[30, 12, 6, 99]),
        &loaded_with(&[25, 12, 5, 99]),
    );
    let both = [was(), loaded_with(&[25, 12, 6]), loaded_with(&[40, 12, 10])];
    assert_told("ammo", both, &loaded_with(&[25, 12, 10]));
}

/// The player emptied the slot beside an empty one, which the patch fills.
#[test]
fn a_number_that_becomes_its_neighbours_keeps_its_place() {
    assert_merged(
        loaded_with(&[12, 0, 6]),
        loaded_with(&[0, 0, 6]),
        loaded_with(&[12, 30, 6]),
        &loaded_with(&[0, 30, 6]),
    );
}

/// The player shot one arrow of three; the patch gives one more.
#[test]
fn equal_elements_are_counted() {
    assert_merged(
        named(&["arrow"; 3]),
        named(&["arrow"; 2]),
        named(&["arrow"; 4]),
        &named(&["arrow"; 3]),
    );
    assert_merged(
        named(&["arrow"; 3]),
        named(&["arrow"; 2]),
        named(&["arrow", "arrow", "arrow", "bow"]),
        &named(&["arrow", "arrow", "bow"]),
    );
}

#[test]
fn a_type_that_carries_its_rule_keeps_it_in_an_element() {
    let of = |kills, longest, current, max| {
        bag(&[SheetItem {
            kills: Counter(kills),
            longest: Best(longest),
            health: Gauge { current, max },
            ..item("sword")
        }])
    };
    assert_merged(
        of(5, 2.0, 100.0, 100.0),
        of(8, 9.0, 60.0, 100.0),
        of(7, 4.0, 150.0, 150.0),
        &of(10, 9.0, 110.0, 150.0),
    );
}

/// The player wore the sword out and found a bow, the patch made the sword hit harder and gives
/// an axe: there is one sword.
#[test]
fn a_variant_with_fields_is_known_by_the_name_it_holds() {
    let blade = |name: &str, wear, damage| SheetTool::Blade {
        name: name.to_owned(),
        wear,
        damage,
    };
    let belt = |tools: &[SheetTool]| {
        let tools = tools.to_vec();
        level(|world| {
            place(world, 1, SheetBelt { tools });
        })
    };
    let (merged, _) = laid(
        &belt(&[blade("sword", 0, 1)]),
        &belt(&[blade("sword", 5, 1), blade("bow", 0, 1)]),
        &belt(&[blade("sword", 0, 9), blade("axe", 0, 1)]),
    );
    let belt: SheetBelt = value(&merged, 1).expect("it holds one");
    let names = belt.tools.iter().map(|SheetTool::Blade { name, .. }| name);
    assert!(names.eq(["sword", "axe", "bow"]), "{:?}", belt.tools);
}
