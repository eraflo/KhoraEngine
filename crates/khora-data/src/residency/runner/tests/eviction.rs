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

//! The eviction of the residencies' copies: what nothing wants, dependents first, within the budget.

use super::*;

/// **The eviction frees the copies nothing wants through release, dependents first.**
///
/// Twenty branches, each depending on its own leaf, are named by a resource
/// that then goes. Each maintenance frees at most sixteen copies: the
/// branches first, then the leaves no branch depends on any more. Every
/// copy is released once, through its residency's release.
#[test]
fn eviction_frees_unnamed_copies_through_release_dependents_first() {
    let mut rig = Rig::new();
    let pairs: Vec<(AssetUUID, AssetUUID)> = (0..20)
        .map(|i| {
            (
                AssetUUID::new_v5(&format!("branches/{i}")),
                AssetUUID::new_v5(&format!("leaves/{i}")),
            )
        })
        .collect();
    for (branch, leaf) in &pairs {
        rig.land_leaf(*leaf, "leaf");
        rig.land_branch(*branch, "branch", &[*leaf]);
    }
    rig.runtime.resources.insert(Grove(
        pairs
            .iter()
            .map(|(branch, _)| AssetRef::Asset(*branch))
            .collect(),
    ));
    rig.frames(3);
    for (branch, leaf) in &pairs {
        assert!(
            rig.branch_copy(*branch).is_some() && rig.leaf_copy(*leaf).is_some(),
            "the premise: every branch and leaf is made"
        );
    }

    rig.runtime.resources.remove::<Grove>();
    let mut eviction = AssetEviction::new();
    assert_eq!(
        eviction.max_per_frame(),
        16,
        "the premise: the default budget"
    );
    let mut ticks = Vec::new();
    for _ in 0..3 {
        let before = rig.bench().events().len();
        let freed = rig.maintenance_with(&mut eviction);
        let events = rig.bench().events()[before..].to_vec();
        ticks.push((freed, events));
    }

    let counts: Vec<(usize, usize, usize)> = ticks
        .iter()
        .map(|(freed, events)| {
            (
                *freed,
                Bench::released_in(events, Branch::NAME).len(),
                Bench::released_in(events, Leaf::NAME).len(),
            )
        })
        .collect();
    assert_eq!(
        counts,
        vec![(16, 16, 0), (16, 4, 12), (8, 0, 8)],
        "(freed, branches, leaves) per maintenance: sixteen at most, branches first"
    );
    let (_, second) = &ticks[1];
    let first_leaf = second.iter().position(
        |event| matches!(event, Event::Released { residency, .. } if *residency == Leaf::NAME),
    );
    let last_branch = second.iter().rposition(
        |event| matches!(event, Event::Released { residency, .. } if *residency == Branch::NAME),
    );
    assert!(
        last_branch < first_leaf,
        "within a maintenance, every branch is released before any leaf: {second:?}"
    );

    let made: HashSet<Made> = rig
        .bench()
        .events()
        .iter()
        .filter_map(|event| match event {
            Event::Made { copy, .. } => Some(*copy),
            _ => None,
        })
        .collect();
    let released: Vec<Made> = [Branch::NAME, Leaf::NAME]
        .into_iter()
        .flat_map(|residency| rig.bench().released(residency))
        .collect();
    assert_eq!(released.len(), made.len(), "each copy is released once");
    assert_eq!(
        released.into_iter().collect::<HashSet<Made>>(),
        made,
        "every copy made is released"
    );
    for (branch, leaf) in &pairs {
        assert_eq!(rig.branch_copy(*branch), None, "{branch:?} is evicted");
        assert_eq!(rig.leaf_copy(*leaf), None, "{leaf:?} is evicted");
    }
}

/// **A copy a resource or a script field names is not evicted.**
///
/// One branch is named by a resource, one by a script field, one by a script
/// field whose entity then goes. The maintenance keeps the first two and the
/// leaves they depend on; it evicts the third, and then its leaf.
#[test]
fn a_copy_a_resource_or_a_script_field_names_is_not_evicted() {
    let mut rig = Rig::new();
    let [oak, elm, ash] = ["branches/oak", "branches/elm", "branches/ash"].map(AssetUUID::new_v5);
    let [acorn, seed, nut] = ["leaves/acorn", "leaves/seed", "leaves/nut"].map(AssetUUID::new_v5);
    for (branch, label, leaf, leaf_label) in [
        (oak, "oak", acorn, "acorn"),
        (elm, "elm", seed, "seed"),
        (ash, "ash", nut, "nut"),
    ] {
        rig.land_leaf(leaf, leaf_label);
        rig.land_branch(branch, label, &[leaf]);
    }
    rig.runtime
        .resources
        .insert(Grove(vec![AssetRef::Asset(oak)]));
    rig.name(elm);
    let gone = rig.name(ash);
    rig.frames(3);
    let (Some(ash_copy), Some(nut_copy)) = (rig.branch_copy(ash), rig.leaf_copy(nut)) else {
        panic!("the premise: every branch and leaf is made");
    };

    rig.world.despawn(gone);
    rig.maintenance();

    assert!(
        rig.branch_copy(oak).is_some(),
        "a resource's branch is kept"
    );
    assert!(
        rig.branch_copy(elm).is_some(),
        "a script field's branch is kept"
    );
    for leaf in [acorn, seed] {
        assert!(
            rig.leaf_copy(leaf).is_some(),
            "{leaf:?}, which a kept branch depends on, is kept"
        );
    }
    assert_eq!(
        rig.bench().released(Branch::NAME),
        vec![ash_copy],
        "the branch nothing names any more is evicted"
    );
    assert_eq!(
        rig.bench().released(Leaf::NAME),
        vec![nut_copy],
        "then the leaf only it depended on"
    );
}

/// **A copy only an unnamed, waiting dependent depends on is evicted.**
///
/// A branch names two leaves, one of which never lands: the other is made,
/// and the branch waits. Once nothing names the branch any more, the leaf it
/// waited beside is wanted by nothing, and the maintenance evicts it.
#[test]
fn a_copy_only_an_unnamed_waiting_dependent_depends_on_is_evicted() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    let [acorn, seed] = ["leaves/acorn", "leaves/seed"].map(AssetUUID::new_v5);
    rig.land_leaf(acorn, "acorn");
    rig.land_branch(oak, "oak", &[acorn, seed]);
    let naming = rig.name(oak);
    rig.frames(3);
    let Some(acorn_copy) = rig.leaf_copy(acorn) else {
        panic!("the premise: the leaf that landed is made");
    };
    assert!(
        rig.branch_ledger().is_waiting(&oak),
        "the premise: the branch waits for the leaf that never landed"
    );

    rig.world.despawn(naming);
    for _ in 0..3 {
        rig.frame();
        rig.maintenance();
    }

    assert_eq!(
        rig.leaf_copy(acorn),
        None,
        "a leaf only an unnamed branch waits beside is evicted"
    );
    assert_eq!(rig.bench().released(Leaf::NAME), vec![acorn_copy]);
}
