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

//! Dependencies: a branch waits for its leaves' device copies, follows them when remade, leaves with them.

use super::*;
use crate::assets::LivenessConfig;

/// Frames enough for every named branch and the leaves it depends on to be made.
const SETTLE: usize = 3;

/// **A copy waits for its dependency's device copy, then is made.**
///
/// The branch is named and stored, its leaf is not: no make of the branch is
/// tried, however many frames pass. The frame the leaf lands, the leaf is
/// made and so is the branch.
#[test]
fn a_copy_waits_for_its_dependencys_device_copy_then_is_made() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    let acorn = AssetUUID::new_v5("leaves/acorn");
    rig.name(oak);
    rig.land_branch(oak, "oak", &[acorn]);
    rig.frames(SETTLE);

    assert_eq!(
        rig.branch_copy(oak),
        None,
        "no copy while its leaf has none"
    );
    assert_eq!(
        rig.bench().attempts_of("oak"),
        0,
        "no make is tried while it waits"
    );
    assert!(rig.branch_ledger().is_waiting(&oak), "the branch waits");

    rig.land_leaf(acorn, "acorn");
    rig.frame();

    assert_eq!(
        rig.leaf_copy(acorn).map(|copy| copy.label),
        Some("acorn"),
        "the leaf a branch waits for is made"
    );
    assert_eq!(
        rig.branch_copy(oak).map(|copy| copy.label),
        Some("oak"),
        "the branch is made the frame its leaf's copy is"
    );
    assert!(!rig.branch_ledger().is_waiting(&oak), "it waits no more");
}

/// **A dependency's copy made again remakes its dependents only.**
///
/// Two branches each depend on a leaf, a third on none. The first leaf is
/// replaced: its copy is made again, and so is the branch depending on it,
/// once; the other branches and leaf are left alone.
#[test]
fn a_dependencys_copy_replaced_remakes_its_dependents_only() {
    let mut rig = Rig::new();
    let [oak, elm, ash] = ["branches/oak", "branches/elm", "branches/ash"].map(AssetUUID::new_v5);
    let [acorn, seed] = ["leaves/acorn", "leaves/seed"].map(AssetUUID::new_v5);
    rig.land_leaf(acorn, "acorn v1");
    rig.land_leaf(seed, "seed");
    rig.land_branch(oak, "oak", &[acorn]);
    rig.land_branch(elm, "elm", &[seed]);
    rig.land_branch(ash, "ash", &[]);
    for branch in [oak, elm, ash] {
        rig.name(branch);
    }
    rig.frames(SETTLE);
    for branch in [oak, elm, ash] {
        assert!(
            rig.branch_copy(branch).is_some(),
            "the premise: {branch:?} is made"
        );
    }

    rig.land_leaf(acorn, "acorn v2");
    rig.frames(2);

    assert_eq!(
        rig.leaf_copy(acorn).map(|copy| copy.label),
        Some("acorn v2"),
        "the replaced leaf is made again"
    );
    assert_eq!(
        rig.bench().attempts_of("oak"),
        2,
        "the branch depending on it is made again, once"
    );
    for label in ["elm", "ash", "seed"] {
        assert_eq!(
            rig.bench().attempts_of(label),
            1,
            "`{label}`, which depends on nothing that changed, is not made again"
        );
    }
}

/// **A dependency's copy gone takes its dependents off.**
///
/// The leaf leaves the store: its copy goes, and so does the branch's built
/// on it, both released at maintenance. Another branch is left alone. The
/// branch waits, and is made again the frame its leaf lands again.
#[test]
fn a_dependencys_copy_gone_takes_its_dependents_off() {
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
    rig.frame();

    assert_eq!(rig.leaf_copy(acorn), None, "the leaf's copy goes with it");
    assert_eq!(
        rig.branch_copy(oak),
        None,
        "the branch built on it goes too"
    );
    assert!(rig.branch_copy(elm).is_some(), "the other branch stays");
    assert!(
        rig.branch_ledger().is_waiting(&oak),
        "the branch waits for its leaf"
    );

    rig.maintenance();
    assert_eq!(rig.bench().released(Branch::NAME), vec![oak_copy]);
    assert_eq!(rig.bench().released(Leaf::NAME), vec![acorn_copy]);

    rig.land_leaf(acorn, "acorn");
    rig.frame();
    assert!(
        rig.branch_copy(oak).is_some(),
        "the branch is made again the frame its leaf lands again"
    );
}

/// **A dependency replaced while nothing depends on it is made again before a dependent binds it.**
///
/// The only branch depending on a leaf is evicted, one copy freed a run: the
/// leaf's copy, wanted while the branch held it, stays a while, wanted by nothing.
/// The leaf is replaced, then the branch named again: the leaf's copy the
/// branch binds is the one made from the replacing source.
#[test]
fn a_dependency_replaced_while_nothing_depends_on_it_is_made_again_before_a_dependent_binds_it() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    let acorn = AssetUUID::new_v5("leaves/acorn");
    rig.land_leaf(acorn, "acorn v1");
    rig.land_branch(oak, "oak", &[acorn]);
    let naming = rig.name(oak);
    rig.frames(SETTLE);
    assert!(
        rig.branch_copy(oak).is_some() && rig.leaf_copy(acorn).is_some(),
        "the premise: the branch and its leaf are made"
    );

    rig.world.despawn(naming);
    rig.runtime.resources.insert(LivenessConfig {
        min_dormant_runs: 0,
        max_dormant_seconds: 0.0,
        frees_per_run: 1,
    });
    rig.maintenance_with(&mut AssetEviction::new());
    assert_eq!(
        rig.branch_copy(oak),
        None,
        "the premise: the branch is evicted"
    );
    assert!(
        rig.leaf_copy(acorn).is_some(),
        "the premise: the leaf's copy is left for a later maintenance"
    );

    rig.land_leaf(acorn, "acorn v2");
    rig.name(oak);
    rig.frames(SETTLE);

    assert!(rig.branch_copy(oak).is_some(), "the branch is made again");
    assert_eq!(
        rig.leaf_copy(acorn).map(|copy| copy.label),
        Some("acorn v2"),
        "the leaf's copy the branch binds is made from the replacing source"
    );
}

/// **A dependent refused again keeps no copy bound to a released dependency.**
///
/// The leaf is replaced and the branch's remake is refused. Whatever the
/// store holds for the branch after the maintenance, it is not the copy made
/// on the leaf's copy the maintenance released.
#[test]
fn a_dependent_refused_again_keeps_no_copy_bound_to_a_released_dependency() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    let acorn = AssetUUID::new_v5("leaves/acorn");
    rig.land_leaf(acorn, "acorn v1");
    rig.land_branch(oak, "oak", &[acorn]);
    rig.name(oak);
    rig.frames(SETTLE);
    let (Some(oak_copy), Some(acorn_copy)) = (rig.branch_copy(oak), rig.leaf_copy(acorn)) else {
        panic!("the premise: the branch and its leaf are made");
    };

    rig.bench().refuse("oak");
    rig.land_leaf(acorn, "acorn v2");
    rig.frame();
    assert_eq!(
        rig.bench().attempts_of("oak"),
        2,
        "the premise: the branch's remake is tried, and refused"
    );
    rig.maintenance();

    let bound_to_released = rig.branch_copy(oak) == Some(oak_copy)
        && rig.bench().released(Leaf::NAME).contains(&acorn_copy);
    assert!(
        !bound_to_released,
        "the store holds the branch copy made on {acorn_copy:?}, which the maintenance released"
    );
}

/// **A copy that waited while unnamed is made once named again and its dependency lands.**
///
/// A branch waits for a leaf that has not landed; nothing names it any more,
/// and the maintenance forgets its wait. The leaf lands, then an entity names
/// the branch again: the branch is made on the leaf's copy.
#[test]
fn a_copy_that_waited_while_unnamed_is_made_once_named_again() {
    let mut rig = Rig::new();
    // The branch's source sleeps through the maintenances while unnamed, as
    // the default floor keeps it; no resolver here would read it again.
    rig.runtime.resources.insert(LivenessConfig {
        min_dormant_runs: 2,
        max_dormant_seconds: 0.0,
        frees_per_run: 16,
    });
    let oak = AssetUUID::new_v5("branches/oak");
    let acorn = AssetUUID::new_v5("leaves/acorn");
    rig.land_branch(oak, "oak", &[acorn]);
    let naming = rig.name(oak);
    rig.frames(SETTLE);
    assert!(
        rig.branch_ledger().is_waiting(&oak),
        "the premise: the branch waits for its leaf"
    );

    rig.world.despawn(naming);
    rig.frame();
    rig.maintenance();
    rig.land_leaf(acorn, "acorn");
    rig.frame();
    rig.maintenance();

    rig.name(oak);
    rig.frames(SETTLE);
    assert_eq!(
        rig.branch_copy(oak).map(|copy| copy.label),
        Some("oak"),
        "named again, the branch is made"
    );
    assert_eq!(
        rig.leaf_copy(acorn).map(|copy| copy.label),
        Some("acorn"),
        "and so is the leaf it depends on"
    );
}
