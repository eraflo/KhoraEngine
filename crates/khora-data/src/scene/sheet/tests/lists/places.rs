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

//! Where a merged list puts its elements.

use super::*;

#[test]
fn additions_at_one_place_are_the_levels_then_the_players() {
    assert_merged(
        named(&["sword"]),
        named(&["sword", "bow", "axe"]),
        named(&["sword", "shield", "helmet"]),
        &named(&["sword", "shield", "helmet", "bow", "axe"]),
    );
    // Before all others too, and in a list that held nothing.
    assert_merged(
        named(&["sword"]),
        named(&["bow", "sword"]),
        named(&["shield", "sword"]),
        &named(&["shield", "bow", "sword"]),
    );
    assert_merged(
        named(&[]),
        named(&["bow"]),
        named(&["shield"]),
        &named(&["shield", "bow"]),
    );
}

/// An order is one side's, a change the other's: both are kept, whoever did which.
#[test]
fn a_list_reordered_by_one_side_keeps_the_changes_of_the_other() {
    let was = || bag(&[item("sword"), item("bow"), item("potion")]);
    let changed = || bag(&[item("sword"), worn("bow", 7), item("potion")]);
    let both = bag(&[item("potion"), item("sword"), worn("bow", 7)]);
    let reordered = || bag(&[item("potion"), item("sword"), item("bow")]);
    assert_merged(was(), reordered(), changed(), &both);
    assert_merged(was(), changed(), reordered(), &both);

    // What the player added after the one moved goes with it.
    let and_more = bag(&[item("potion"), item("axe"), item("sword"), item("bow")]);
    let both = bag(&[item("potion"), item("axe"), item("sword"), worn("bow", 7)]);
    assert_merged(was(), and_more, changed(), &both);
}

/// The player put the last first, the patch the first last.
#[test]
fn a_list_both_reordered_has_the_moves_of_both() {
    assert_merged(
        named(&["sword", "bow", "axe", "potion"]),
        named(&["potion", "sword", "bow", "axe"]),
        named(&["bow", "axe", "potion", "sword"]),
        &named(&["potion", "bow", "axe", "sword"]),
    );
}
