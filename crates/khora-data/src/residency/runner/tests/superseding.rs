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

//! Superseding: a replaced copy stays until no copy is made with it; a gone one unbinds its dependents.

use super::*;
use crate::residency::MadeFrom;

/// Frames enough for every named branch and the leaves it depends on to be made.
const SETTLE: usize = 3;

/// What the runner keeps about the leaves' copies.
fn leaf_ledger(rig: &Rig) -> Arc<ResidencyLedger<Leaf>> {
    rig.store.ledger::<ResidencyLedger<Leaf>>()
}

/// Returns how many times `residency` released `copy`.
fn releases_of(rig: &Rig, residency: &'static str, copy: Made) -> usize {
    rig.bench()
        .released(residency)
        .iter()
        .filter(|released| **released == copy)
        .count()
}

/// **A record answers for the dependency copy it was made with, at that generation only.**
#[test]
fn made_with_answers_for_the_dependency_copy_at_its_generation_only() {
    let [oak, acorn, seed] = ["branches/oak", "leaves/acorn", "leaves/seed"].map(AssetUUID::new_v5);
    let mut made = MadeFrom::<Branch>::default();
    made.made(oak, 1, vec![(acorn, 7)]);

    assert!(made.made_with(&acorn, 7), "made with the acorn's copy 7");
    assert!(
        !made.made_with(&acorn, 8),
        "not with another copy of the acorn"
    );
    assert!(!made.made_with(&seed, 7), "not with another dependency");

    made.made(oak, 2, vec![(acorn, 8)]);
    assert!(
        !made.made_with(&acorn, 7),
        "a copy made again answers for its new dependency copy only"
    );
    assert!(made.made_with(&acorn, 8));
}

/// **A copy waiting or forgotten was made with nothing.**
#[test]
fn a_waiting_or_forgotten_copy_was_made_with_nothing() {
    let [oak, elm, acorn] = ["branches/oak", "branches/elm", "leaves/acorn"].map(AssetUUID::new_v5);
    let mut made = MadeFrom::<Branch>::default();
    made.made(oak, 1, vec![(acorn, 7)]);
    made.made(elm, 1, vec![(acorn, 7)]);

    made.wait(oak, vec![acorn]);
    assert!(
        made.made_with(&acorn, 7),
        "the elm still answers for the acorn's copy"
    );
    made.forget(&elm);
    assert!(
        !made.made_with(&acorn, 7),
        "neither a waiting copy nor a forgotten one was made with it"
    );
}

/// **A replaced dependency stays until its dependents are remade.**
///
/// The leaf is replaced: the branch's copy stays in the store, the one made
/// on the old leaf, and the maintenance keeps the old leaf for it. Once the
/// branch is made again on the new leaf, the next maintenance releases the
/// old leaf and the old branch.
#[test]
fn a_replaced_dependency_stays_until_its_dependents_are_remade() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    let acorn = AssetUUID::new_v5("leaves/acorn");
    rig.land_leaf(acorn, "acorn v1");
    rig.land_branch(oak, "oak", &[acorn]);
    rig.name(oak);
    rig.frames(SETTLE);
    let (Some(old_oak), Some(old_acorn)) = (rig.branch_copy(oak), rig.leaf_copy(acorn)) else {
        panic!("the premise: the branch and its leaf are made");
    };

    rig.land_leaf(acorn, "acorn v2");
    rig.run(Leaf::NAME);
    assert_eq!(
        rig.leaf_copy(acorn).map(|copy| copy.label),
        Some("acorn v2"),
        "the premise: the leaf is made again"
    );
    assert_eq!(
        rig.branch_copy(oak),
        Some(old_oak),
        "the branch stays in the store, still the copy made on the old leaf"
    );

    rig.maintenance();
    assert_eq!(
        releases_of(&rig, Leaf::NAME, old_acorn),
        0,
        "the old leaf is kept while the branch in the store was made with it"
    );
    assert!(
        rig.bench().released(Branch::NAME).is_empty(),
        "the branch is not released"
    );

    rig.run(Branch::NAME);
    let Some(new_oak) = rig.branch_copy(oak) else {
        panic!("the branch is made again");
    };
    assert_ne!(new_oak.id, old_oak.id, "a new copy, on the new leaf");

    rig.maintenance();
    assert_eq!(
        rig.bench().released(Leaf::NAME),
        vec![old_acorn],
        "the next maintenance releases the old leaf, and only it"
    );
    assert_eq!(rig.bench().released(Branch::NAME), vec![old_oak]);
    assert_eq!(rig.branch_copy(oak), Some(new_oak), "the new branch stays");
    assert_eq!(
        leaf_ledger(&rig).superseded_count(),
        0,
        "nothing superseded is left"
    );
}

/// **A superseded copy is released once no copy was made with it.**
///
/// Two branches are made on one leaf. The leaf is replaced while one
/// branch's remake is refused: the old leaf is kept for it. Once that branch
/// is made again, the next maintenance releases the old leaf, once.
#[test]
fn a_superseded_copy_is_released_once_no_copy_was_made_with_it() {
    let mut rig = Rig::new();
    let [oak, elm] = ["branches/oak", "branches/elm"].map(AssetUUID::new_v5);
    let acorn = AssetUUID::new_v5("leaves/acorn");
    rig.land_leaf(acorn, "acorn v1");
    rig.land_branch(oak, "oak", &[acorn]);
    rig.land_branch(elm, "elm", &[acorn]);
    rig.name(oak);
    rig.name(elm);
    rig.frames(SETTLE);
    let (Some(old_oak), Some(old_elm), Some(old_acorn)) = (
        rig.branch_copy(oak),
        rig.branch_copy(elm),
        rig.leaf_copy(acorn),
    ) else {
        panic!("the premise: both branches and their leaf are made");
    };

    rig.bench().refuse("elm");
    rig.land_leaf(acorn, "acorn v2");
    rig.frame();
    rig.maintenance();
    assert_ne!(
        rig.branch_copy(oak).map(|copy| copy.id),
        Some(old_oak.id),
        "the premise: the oak is made again on the new leaf"
    );
    assert_eq!(
        rig.branch_copy(elm),
        Some(old_elm),
        "the elm, refused, keeps its copy made on the old leaf"
    );
    assert_eq!(
        releases_of(&rig, Leaf::NAME, old_acorn),
        0,
        "the old leaf is kept: the elm was made with it"
    );
    assert_eq!(
        releases_of(&rig, Branch::NAME, old_oak),
        1,
        "the old oak, which nothing was made with, is released"
    );

    rig.bench().accept("elm");
    rig.frame();
    rig.maintenance();
    assert_ne!(
        rig.branch_copy(elm),
        Some(old_elm),
        "the premise: the elm is made again"
    );
    assert_eq!(
        releases_of(&rig, Leaf::NAME, old_acorn),
        1,
        "the old leaf is released at the maintenance after its last dependent is remade"
    );

    rig.frame();
    rig.maintenance();
    assert_eq!(releases_of(&rig, Leaf::NAME, old_acorn), 1, "released once");
    assert_eq!(leaf_ledger(&rig).superseded_count(), 0);
}

/// **A dependency gone still unbinds its dependents.**
///
/// The leaf leaves the store: there is nothing to make its branch again on.
/// The leaf's run takes the branch made on it off at once, before the
/// branch's run; both are retired, not superseded, and released at the
/// next maintenance. A branch on another leaf stays.
#[test]
fn a_dependency_gone_still_unbinds_its_dependents() {
    let mut rig = Rig::new();
    let [oak, elm] = ["branches/oak", "branches/elm"].map(AssetUUID::new_v5);
    let [acorn, seed] = ["leaves/acorn", "leaves/seed"].map(AssetUUID::new_v5);
    rig.land_leaf(acorn, "acorn");
    rig.land_leaf(seed, "seed");
    rig.land_branch(oak, "oak", &[acorn]);
    rig.land_branch(elm, "elm", &[seed]);
    rig.name(oak);
    rig.name(elm);
    rig.frames(SETTLE);
    let (Some(oak_copy), Some(acorn_copy)) = (rig.branch_copy(oak), rig.leaf_copy(acorn)) else {
        panic!("the premise: the branch and its leaf are made");
    };

    rig.remove_leaf(acorn);
    rig.run(Leaf::NAME);
    assert_eq!(rig.leaf_copy(acorn), None, "the leaf's copy goes");
    assert_eq!(
        rig.branch_copy(oak),
        None,
        "the branch made on it goes in the same run"
    );
    assert!(rig.branch_copy(elm).is_some(), "the other branch stays");
    assert_eq!(
        leaf_ledger(&rig).superseded_count(),
        0,
        "a copy gone is retired, not superseded"
    );
    assert_eq!(leaf_ledger(&rig).retired_count(), 1);

    rig.maintenance();
    assert_eq!(rig.bench().released(Leaf::NAME), vec![acorn_copy]);
    assert_eq!(rig.bench().released(Branch::NAME), vec![oak_copy]);
}

/// **A refused remake keeps the superseded dependency until the dependent goes.**
///
/// The leaf is replaced and the branch's remake is refused, run after run:
/// the branch keeps its copy made on the old leaf, and the old leaf is kept
/// for it. The branch's source goes: the next maintenance releases both.
#[test]
fn a_refused_remake_keeps_the_superseded_dependency_until_the_dependent_goes() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    let acorn = AssetUUID::new_v5("leaves/acorn");
    rig.land_leaf(acorn, "acorn v1");
    rig.land_branch(oak, "oak", &[acorn]);
    rig.name(oak);
    rig.frames(SETTLE);
    let (Some(old_oak), Some(old_acorn)) = (rig.branch_copy(oak), rig.leaf_copy(acorn)) else {
        panic!("the premise: the branch and its leaf are made");
    };

    rig.bench().refuse("oak");
    rig.land_leaf(acorn, "acorn v2");
    for _ in 0..3 {
        rig.frame();
        rig.maintenance();
        assert_eq!(
            rig.branch_copy(oak),
            Some(old_oak),
            "the branch keeps its copy made on the old leaf"
        );
        assert_eq!(
            releases_of(&rig, Leaf::NAME, old_acorn),
            0,
            "the old leaf is kept for it"
        );
    }
    assert!(
        rig.bench().attempts_of("oak") > 2,
        "the premise: the remake is tried run after run"
    );

    rig.remove_branch(oak);
    rig.frame();
    assert_eq!(
        rig.branch_copy(oak),
        None,
        "the branch goes with its source"
    );
    rig.maintenance();
    assert_eq!(
        releases_of(&rig, Branch::NAME, old_oak),
        1,
        "the branch is released"
    );
    assert_eq!(
        releases_of(&rig, Leaf::NAME, old_acorn),
        1,
        "and so is the old leaf nothing is made with any more"
    );
}

/// **A dependency replaced twice keeps only the copy a held copy was made with.**
///
/// The branch's remakes are refused while its leaf is replaced twice. The
/// second copy of the leaf, which nothing was made with, is released at the
/// next maintenance; the first is kept for the branch until it is made again.
#[test]
fn a_dependency_replaced_twice_keeps_only_the_copy_a_held_copy_was_made_with() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    let acorn = AssetUUID::new_v5("leaves/acorn");
    rig.land_leaf(acorn, "acorn v1");
    rig.land_branch(oak, "oak", &[acorn]);
    rig.name(oak);
    rig.frames(SETTLE);
    let (Some(old_oak), Some(first_acorn)) = (rig.branch_copy(oak), rig.leaf_copy(acorn)) else {
        panic!("the premise: the branch and its leaf are made");
    };

    rig.bench().refuse("oak");
    rig.land_leaf(acorn, "acorn v2");
    rig.frame();
    let Some(second_acorn) = rig.leaf_copy(acorn) else {
        panic!("the premise: the leaf is made again");
    };
    rig.land_leaf(acorn, "acorn v3");
    rig.frame();
    rig.maintenance();

    assert_eq!(rig.branch_copy(oak), Some(old_oak), "the branch stays");
    assert_eq!(
        releases_of(&rig, Leaf::NAME, second_acorn),
        1,
        "the second leaf, which nothing was made with, is released"
    );
    assert_eq!(
        releases_of(&rig, Leaf::NAME, first_acorn),
        0,
        "the first leaf is kept: the branch in the store was made with it"
    );

    rig.bench().accept("oak");
    rig.frame();
    rig.maintenance();
    assert_ne!(
        rig.branch_copy(oak),
        Some(old_oak),
        "the premise: the branch is made again"
    );
    assert_eq!(
        rig.leaf_copy(acorn).map(|copy| copy.label),
        Some("acorn v3")
    );
    assert_eq!(
        releases_of(&rig, Leaf::NAME, first_acorn),
        1,
        "the first leaf is released once the branch is made again"
    );
    assert_eq!(releases_of(&rig, Branch::NAME, old_oak), 1);
}

/// **An evicted dependent drops its hold on a superseded copy.**
///
/// The leaf is replaced and the branch's remake refused: the old leaf is
/// kept for the branch. Nothing names the branch any more: once it is
/// evicted, the old leaf is released.
#[test]
fn an_evicted_dependent_drops_its_hold_on_a_superseded_copy() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    let acorn = AssetUUID::new_v5("leaves/acorn");
    rig.land_leaf(acorn, "acorn v1");
    rig.land_branch(oak, "oak", &[acorn]);
    let naming = rig.name(oak);
    rig.frames(SETTLE);
    let (Some(old_oak), Some(old_acorn)) = (rig.branch_copy(oak), rig.leaf_copy(acorn)) else {
        panic!("the premise: the branch and its leaf are made");
    };

    rig.bench().refuse("oak");
    rig.land_leaf(acorn, "acorn v2");
    rig.frame();
    rig.maintenance();
    assert_eq!(
        releases_of(&rig, Leaf::NAME, old_acorn),
        0,
        "the premise: the old leaf is kept for the branch"
    );

    rig.world.despawn(naming);
    rig.maintenance();
    assert_eq!(
        releases_of(&rig, Branch::NAME, old_oak),
        1,
        "the branch nothing names is evicted"
    );
    rig.maintenance();
    assert_eq!(
        releases_of(&rig, Leaf::NAME, old_acorn),
        1,
        "the old leaf goes once the branch made with it is evicted"
    );
}
