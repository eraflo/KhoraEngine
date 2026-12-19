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

//! The eviction of the residencies' copies: what nothing wants, dependents
//! first, once it has slept long enough, a bounded number a run.

use super::*;
use crate::assets::eviction::Holder;
use crate::assets::LivenessConfig;
use crate::assets::NamedSet;
use crate::residency::runner::Superseded;
use crate::residency::ResidencyRegistration;

/// A liveness whose copies sleep `runs` maintenance runs and `seconds` of real time, sixteen freed a run.
fn sleeping(runs: u32, seconds: f64) -> LivenessConfig {
    LivenessConfig {
        min_dormant_runs: runs,
        max_dormant_seconds: seconds,
        frees_per_run: 16,
    }
}

/// The copies of the residency `name`, reached without its type.
fn copies_of(name: &str) -> &'static dyn crate::residency::ResidencyCopies {
    ResidencyRegistration::named(name)
        .expect("a registered residency")
        .copies
}

/// Stores a leaf under `uuid` more times than the journal keeps, so the leaves' next run reads a resync.
fn overflow_leaves(rig: &Rig, uuid: AssetUUID) {
    let leaves = rig.store.store::<LeafSource>();
    let mut leaves = leaves.write().expect("the leaf store");
    for _ in 0..=ARRIVALS_KEPT {
        leaves.insert(
            uuid,
            AssetHandle::new(LeafSource {
                label: "busy",
                alive: Arc::new(()),
            }),
        );
    }
}

/// **The eviction frees the copies nothing wants through release, dependents first.**
///
/// Twenty branches, each depending on its own leaf, are named by a resource
/// that then goes. Each maintenance frees at most sixteen copies, the
/// sources nothing names any more among them: the branch copies first, then
/// the leaf copies no branch depends on any more, a device copy before a
/// source that fell asleep in the same run. Every copy is released once,
/// through its residency's release.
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
        rig.runtime
            .resources
            .get::<LivenessConfig>()
            .map(|config| config.frees_per_run),
        Some(16),
        "the premise: sixteen copies freed a run"
    );
    let mut ticks = Vec::new();
    for _ in 0..4 {
        let before = rig.bench().events().len();
        let freed = rig.maintenance_with(&mut eviction);
        let events = rig.bench().events()[before..].to_vec();
        ticks.push((freed, events));
    }

    let counts: Vec<(usize, usize)> = ticks
        .iter()
        .map(|(_, events)| {
            (
                Bench::released_in(events, Branch::NAME).len(),
                Bench::released_in(events, Leaf::NAME).len(),
            )
        })
        .collect();
    assert_eq!(
        counts,
        vec![(16, 0), (4, 12), (0, 4), (0, 4)],
        "(branches, leaves) released per maintenance: sixteen frees at most, the sources \
         nothing names taking their share, branches first"
    );
    for ((freed, _), (branches, leaves)) in ticks.iter().zip(&counts) {
        assert!(
            *freed >= branches + leaves,
            "every copy released is counted freed: {freed} < {branches} + {leaves}"
        );
    }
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
/// field whose entity then goes. The maintenances keep the first two and the
/// leaves they depend on; the first evicts the third, and then, the next
/// maintenance, the leaf only it depended on.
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

/// **An unnamed copy stays resident until its sleep ends.**
///
/// A branch nothing names any more is kept by every maintenance for thirty
/// seconds of real time, however many runs pass, and freed by the first
/// maintenance past them.
#[test]
fn an_unnamed_copy_stays_resident_until_its_sleep_ends() {
    let mut rig = Rig::new();
    rig.runtime.resources.insert(sleeping(2, 30.0));
    let oak = AssetUUID::new_v5("branches/oak");
    rig.land_branch(oak, "oak", &[]);
    let naming = rig.name(oak);
    rig.frames(2);
    let Some(copy) = rig.branch_copy(oak) else {
        panic!("the premise: the branch is made");
    };
    let mut eviction = AssetEviction::new();

    rig.world.despawn(naming);
    for second in 0..30 {
        rig.frame();
        rig.maintenance_with(&mut eviction);
        assert_eq!(
            rig.branch_copy(oak),
            Some(copy),
            "unnamed for {second} s, short of its 30 s sleep: it stays resident"
        );
        rig.advance_real(1.0);
    }
    assert!(
        rig.bench().released(Branch::NAME).is_empty(),
        "nothing is released while it sleeps"
    );

    rig.frame();
    rig.maintenance_with(&mut eviction);
    assert_eq!(rig.branch_copy(oak), None, "its sleep over, it is freed");
    assert_eq!(rig.bench().released(Branch::NAME), vec![copy]);
}

/// **With no sleep, an unnamed copy still stays for the floor of runs.**
///
/// No sleep in seconds and a floor of two runs: the maintenance that first
/// sees the branch unnamed and the next keep it; the one after frees it.
#[test]
fn with_no_sleep_an_unnamed_copy_stays_for_the_floor_of_runs() {
    let mut rig = Rig::new();
    rig.runtime.resources.insert(sleeping(2, 0.0));
    let oak = AssetUUID::new_v5("branches/oak");
    rig.land_branch(oak, "oak", &[]);
    let naming = rig.name(oak);
    rig.frames(2);
    let Some(copy) = rig.branch_copy(oak) else {
        panic!("the premise: the branch is made");
    };
    let mut eviction = AssetEviction::new();

    rig.world.despawn(naming);
    for run in ["first seen unnamed", "dormant one run"] {
        rig.frame();
        rig.maintenance_with(&mut eviction);
        assert_eq!(
            rig.branch_copy(oak),
            Some(copy),
            "{run}, below the floor of two runs: it stays resident"
        );
    }

    rig.frame();
    rig.maintenance_with(&mut eviction);
    assert_eq!(rig.branch_copy(oak), None, "dormant two runs: it is freed");
    assert_eq!(rig.bench().released(Branch::NAME), vec![copy]);
}

/// **A copy named again while it sleeps is kept, not made again.**
///
/// The branch's entity goes, and an entity naming it again comes two runs
/// later (a despawn undone): its copy was never released, no new copy is
/// made, and, named, it never goes however long the clock runs.
#[test]
fn a_copy_named_again_while_dormant_is_not_made_again() {
    let mut rig = Rig::new();
    rig.runtime.resources.insert(sleeping(2, 30.0));
    let oak = AssetUUID::new_v5("branches/oak");
    rig.land_branch(oak, "oak", &[]);
    let naming = rig.name(oak);
    rig.frames(2);
    let Some(copy) = rig.branch_copy(oak) else {
        panic!("the premise: the branch is made");
    };
    let mut eviction = AssetEviction::new();

    rig.world.despawn(naming);
    for _ in 0..2 {
        rig.frame();
        rig.maintenance_with(&mut eviction);
        rig.advance_real(1.0);
    }
    assert_eq!(
        rig.branch_copy(oak),
        Some(copy),
        "dormant two runs, short of its sleep: it stays resident"
    );
    rig.name(oak);
    rig.frames(2);
    rig.maintenance_with(&mut eviction);

    assert_eq!(rig.branch_copy(oak), Some(copy), "the same copy is kept");
    assert_eq!(rig.bench().attempts_of("oak"), 1, "no new copy is made");
    for _ in 0..5 {
        rig.advance_real(60.0);
        rig.frame();
        rig.maintenance_with(&mut eviction);
    }
    assert_eq!(
        rig.branch_copy(oak),
        Some(copy),
        "named, it is never freed: its sleep ended when it was named again"
    );
    assert!(rig.bench().released(Branch::NAME).is_empty());
}

/// **A dependent is freed before its dependency.**
///
/// A branch and the leaf it is made on, nothing naming the branch any more,
/// the clock past every sleep: the branch goes first; the leaf, wanted while
/// the branch holds it, sleeps its own floor of runs from then, and goes after.
#[test]
fn a_dependent_is_freed_before_its_dependency() {
    let mut rig = Rig::new();
    rig.runtime.resources.insert(sleeping(2, 30.0));
    let oak = AssetUUID::new_v5("branches/oak");
    let acorn = AssetUUID::new_v5("leaves/acorn");
    rig.land_leaf(acorn, "acorn");
    rig.land_branch(oak, "oak", &[acorn]);
    let naming = rig.name(oak);
    rig.frames(3);
    let (Some(branch), Some(leaf)) = (rig.branch_copy(oak), rig.leaf_copy(acorn)) else {
        panic!("the premise: the branch and its leaf are made");
    };
    let mut eviction = AssetEviction::new();

    rig.world.despawn(naming);
    let (mut branch_freed, mut leaf_freed) = (None, None);
    for run in 1..=12 {
        rig.frame();
        rig.maintenance_with(&mut eviction);
        rig.advance_real(31.0);
        if branch_freed.is_none() && rig.branch_copy(oak).is_none() {
            branch_freed = Some(run);
        }
        if leaf_freed.is_none() && rig.leaf_copy(acorn).is_none() {
            leaf_freed = Some(run);
        }
    }

    let (Some(branch_run), Some(leaf_run)) = (branch_freed, leaf_freed) else {
        panic!("both are freed: the branch at {branch_freed:?}, the leaf at {leaf_freed:?}");
    };
    assert!(
        leaf_run >= branch_run + 2,
        "the leaf is wanted while the branch holds it, then sleeps two runs: \
         the branch freed at run {branch_run}, the leaf at run {leaf_run}"
    );
    assert_eq!(rig.bench().released(Branch::NAME), vec![branch]);
    assert_eq!(rig.bench().released(Leaf::NAME), vec![leaf]);
}

/// **`unwanted` lists the held copies nothing wants, not those a held dependent is made on.**
///
/// Two branches, each on its own leaf; nothing names one of them. Its branch is
/// unwanted; its leaf is still wanted, the unnamed branch's held copy being
/// made on it; the named branch and its leaf are wanted.
#[test]
fn unwanted_lists_the_held_copies_nothing_wants() {
    let mut rig = Rig::new();
    let [oak, ash] = ["branches/oak", "branches/ash"].map(AssetUUID::new_v5);
    let [acorn, nut] = ["leaves/acorn", "leaves/nut"].map(AssetUUID::new_v5);
    rig.land_leaf(acorn, "acorn");
    rig.land_leaf(nut, "nut");
    rig.land_branch(oak, "oak", &[acorn]);
    rig.land_branch(ash, "ash", &[nut]);
    rig.name(oak);
    let gone = rig.name(ash);
    rig.frames(3);
    assert!(
        rig.branch_copy(ash).is_some() && rig.leaf_copy(nut).is_some(),
        "the premise: every branch and leaf is made"
    );

    rig.world.despawn(gone);
    let named = NamedSet::scan(&rig.world, &rig.runtime, &rig.store);

    assert_eq!(
        copies_of(Branch::NAME).unwanted(&rig.runtime, &named),
        vec![ash],
        "the branch nothing names is unwanted"
    );
    assert!(
        copies_of(Leaf::NAME)
            .unwanted(&rig.runtime, &named)
            .is_empty(),
        "every leaf is wanted while a held branch is made on it"
    );
    assert!(
        rig.bench().released(Branch::NAME).is_empty(),
        "listing frees nothing"
    );
}

/// **`unwanted` forgets a waiting copy nothing wants, and does not list it.**
///
/// A branch waits for a leaf that never lands, beside one that did. Once
/// nothing names it, its wait is forgotten, it holds no copy to free, and
/// nothing depends on the leaf it waited beside.
#[test]
fn unwanted_forgets_a_waiting_copy_nothing_wants() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    let [acorn, seed] = ["leaves/acorn", "leaves/seed"].map(AssetUUID::new_v5);
    rig.land_leaf(acorn, "acorn");
    rig.land_branch(oak, "oak", &[acorn, seed]);
    let naming = rig.name(oak);
    rig.frames(3);
    assert!(
        rig.branch_ledger().is_waiting(&oak),
        "the premise: the branch waits for the leaf that never landed"
    );

    rig.world.despawn(naming);
    let named = NamedSet::scan(&rig.world, &rig.runtime, &rig.store);

    assert!(
        copies_of(Branch::NAME)
            .unwanted(&rig.runtime, &named)
            .is_empty(),
        "a waiting branch holds no copy to free"
    );
    assert!(
        !rig.branch_ledger().is_waiting(&oak),
        "nothing wanting it, its wait is forgotten"
    );
    assert!(
        !rig.branch_ledger().depends_on(&acorn),
        "and with it its hold on the leaf"
    );
}

/// **`evict_copy` takes a held copy off and releases it, and says whether one was held.**
///
/// Evicting a leaf a branch is made on retires the branch with it.
#[test]
fn evict_copy_takes_off_and_releases_a_held_copy() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    let acorn = AssetUUID::new_v5("leaves/acorn");
    rig.land_leaf(acorn, "acorn");
    rig.land_branch(oak, "oak", &[acorn]);
    rig.name(oak);
    rig.frames(3);
    let Some(leaf) = rig.leaf_copy(acorn) else {
        panic!("the premise: the leaf is made");
    };
    assert!(
        rig.branch_copy(oak).is_some(),
        "the premise: the branch is made"
    );

    assert!(
        copies_of(Leaf::NAME).evict_copy(&rig.runtime, acorn),
        "a held copy is evicted"
    );
    rig.assert_uses_agree();

    assert_eq!(rig.leaf_copy(acorn), None, "it is out of the store");
    assert_eq!(
        rig.bench().released(Leaf::NAME),
        vec![leaf],
        "and released at once"
    );
    assert_eq!(
        rig.branch_copy(oak),
        None,
        "the branch made on it is retired with it"
    );
    assert!(
        !copies_of(Leaf::NAME).evict_copy(&rig.runtime, acorn),
        "no copy is held any more: nothing is evicted"
    );
}

/// **`holds_made_from` sees a copy of a source held, in flight or kept superseded, and nothing else.**
///
/// A leaf with no copy holds nothing made from it. Its copy held, filed in
/// flight, or kept superseded by a newer one, each holds it; another leaf's
/// copies never do, nor does another residency's.
#[test]
fn holds_made_from_sees_a_copy_held_in_flight_or_superseded() {
    let rig = Rig::new();
    let [acorn, nut] = ["leaves/acorn", "leaves/nut"].map(AssetUUID::new_v5);
    rig.land_leaf(acorn, "acorn");
    rig.land_leaf(nut, "nut");
    let leaves = copies_of(Leaf::NAME);
    let ledger = rig.store.ledger::<ResidencyLedger<Leaf>>();
    let generation = rig
        .store
        .store::<LeafSource>()
        .read()
        .expect("the leaf store")
        .generation(&acorn)
        .expect("the premise: the leaf is stored");
    let copy = || {
        AssetHandle::new(LeafCopy(Made {
            id: 7,
            label: "acorn",
        }))
    };

    assert!(
        !leaves.holds_made_from(&rig.store, acorn),
        "no copy of the leaf exists"
    );

    rig.store
        .store::<LeafCopy>()
        .write()
        .expect("the leaf copies")
        .insert(acorn, copy());
    assert!(
        leaves.holds_made_from(&rig.store, acorn),
        "its copy is held"
    );
    assert!(
        !leaves.holds_made_from(&rig.store, nut),
        "a copy of another leaf holds nothing made from this one"
    );
    assert!(
        !copies_of(Branch::NAME).holds_made_from(&rig.store, acorn),
        "the branches hold no copy of a leaf"
    );
    rig.store
        .store::<LeafCopy>()
        .write()
        .expect("the leaf copies")
        .remove(&acorn);
    assert!(
        !leaves.holds_made_from(&rig.store, acorn),
        "its copy gone, nothing holds it"
    );

    ledger.file_in_flight(acorn, generation, Vec::new());
    assert!(
        leaves.holds_made_from(&rig.store, acorn),
        "its copy is in flight"
    );
    assert!(ledger.take_in_flight(&acorn).is_some());
    assert!(
        !leaves.holds_made_from(&rig.store, acorn),
        "its copy landed nowhere, nothing holds it"
    );

    ledger.supersede(Superseded {
        uuid: acorn,
        generation,
        copy: copy(),
        with: Vec::new(),
    });
    assert!(
        leaves.holds_made_from(&rig.store, acorn),
        "its copy is kept superseded"
    );
    assert!(ledger.release_superseded(acorn, generation).is_some());
    assert!(
        !leaves.holds_made_from(&rig.store, acorn),
        "its superseded copy released, nothing holds it"
    );
}

/// **A sleeping dependency stays resident through a resync of its residency's arrivals.**
///
/// A leaf only a branch was made on: nothing names the branch, it is freed,
/// and the leaf falls asleep, its source unchanged. More leaves then land
/// than the journal keeps, so the leaves' next run reads a resync: asleep one
/// run, below its floor of two, the leaf stays resident until the eviction
/// frees it.
#[test]
fn a_sleeping_dependency_stays_resident_through_a_resync() {
    let mut rig = Rig::new();
    rig.runtime.resources.insert(sleeping(2, 0.0));
    let oak = AssetUUID::new_v5("branches/oak");
    let [acorn, busy] = ["leaves/acorn", "leaves/busy"].map(AssetUUID::new_v5);
    rig.land_leaf(acorn, "acorn");
    rig.land_branch(oak, "oak", &[acorn]);
    let naming = rig.name(oak);
    rig.frames(3);
    let Some(leaf) = rig.leaf_copy(acorn) else {
        panic!("the premise: the leaf is made");
    };
    let mut eviction = AssetEviction::new();

    rig.world.despawn(naming);
    for _ in 0..3 {
        rig.frame();
        rig.maintenance_with(&mut eviction);
    }
    assert_eq!(
        rig.branch_copy(oak),
        None,
        "the premise: the branch is freed"
    );
    rig.frame();
    rig.maintenance_with(&mut eviction);
    assert!(
        eviction
            .dormancy()
            .dormant(Holder::Copies(Leaf::NAME), acorn)
            .is_some(),
        "the premise: the leaf, wanted by no branch any more, sleeps"
    );

    overflow_leaves(&rig, busy);
    rig.frame();

    assert_eq!(
        rig.leaf_copy(acorn),
        Some(leaf),
        "asleep one run, below its floor of two, its source unchanged: it stays resident"
    );
    assert!(
        rig.bench().released(Leaf::NAME).is_empty(),
        "nothing is released before its floor"
    );
}
