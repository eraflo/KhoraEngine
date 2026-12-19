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

//! Shed sources: a source whose bytes were shed is left alone while its copy
//! is current, and asked back before a copy is made from it again, its copy
//! kept meanwhile.

use super::*;
use crate::assets::Restores;

/// Sheds the branch held under `uuid`; returns its value, to restore it with.
fn shed_branch(rig: &Rig, uuid: AssetUUID) -> AssetHandle<BranchSource> {
    let branches = rig.store.store::<BranchSource>();
    let mut branches = branches.write_recovered();
    let value = branches
        .get(&uuid)
        .cloned()
        .expect("the premise: the branch is stored");
    assert!(branches.shed(&uuid), "the premise: the branch is shed");
    value
}

/// Puts `value` back under the shed branch `uuid`.
fn restore_branch(rig: &Rig, uuid: AssetUUID, value: AssetHandle<BranchSource>) {
    assert!(
        rig.store
            .store::<BranchSource>()
            .write_recovered()
            .restore(uuid, value),
        "the branch was shed"
    );
}

/// **A shed source whose copy is current is left alone, and restored is no change.**
///
/// The branch is shed, then restored with its own value: its copy stays, no
/// copy is made or released, and nothing is asked back.
#[test]
fn a_shed_then_restored_source_is_not_made_again() {
    let mut rig = Rig::new();
    let (branch, leaf) = (AssetUUID::new(), AssetUUID::new());
    rig.land_leaf(leaf, "twig");
    rig.land_branch(branch, "oak", &[leaf]);
    rig.name(branch);
    rig.frames(2);
    let made = rig
        .branch_copy(branch)
        .expect("the premise: the branch is made");
    let events = rig.bench().events().len();

    let value = shed_branch(&rig, branch);
    rig.frames(2);
    assert_eq!(
        rig.branch_copy(branch),
        Some(made),
        "its copy stays while the branch is shed"
    );
    assert!(
        rig.store.ledger::<Restores>().take().is_empty(),
        "nothing is made from it: nothing asks it back"
    );

    restore_branch(&rig, branch, value);
    rig.frames(2);

    assert_eq!(
        rig.branch_copy(branch),
        Some(made),
        "restored under its generation, its copy is still current"
    );
    assert_eq!(
        rig.bench().events().len(),
        events,
        "nothing was made or released: {:?}",
        rig.bench().events()
    );
}

/// **A shed source to make again is asked back, its copy kept meanwhile.**
///
/// The leaf a shed branch is made on changes, so the branch must be made
/// again: it is asked back, its copy is kept until it is restored, and it is
/// then made again on the new leaf.
#[test]
fn a_shed_source_to_make_again_is_asked_back_and_its_copy_kept_meanwhile() {
    let mut rig = Rig::new();
    let (branch, leaf) = (AssetUUID::new(), AssetUUID::new());
    rig.land_leaf(leaf, "twig");
    rig.land_branch(branch, "oak", &[leaf]);
    rig.name(branch);
    rig.frames(2);
    let made = rig
        .branch_copy(branch)
        .expect("the premise: the branch is made");
    let value = shed_branch(&rig, branch);

    rig.land_leaf(leaf, "sprig");
    rig.frames(3);

    assert_eq!(
        rig.store.ledger::<Restores>().take(),
        vec![(branch, BRANCH)],
        "the shed branch is asked back"
    );
    assert_eq!(
        rig.branch_copy(branch),
        Some(made),
        "its copy is kept while it waits"
    );
    assert!(
        !rig.bench().released(Branch::NAME).contains(&made),
        "its copy is not released"
    );

    restore_branch(&rig, branch, value);
    rig.frames(2);

    let remade = rig
        .branch_copy(branch)
        .expect("restored, the branch is made again");
    assert_ne!(remade.id, made.id, "a new copy");
    assert_eq!(remade.label, "oak");
    assert_eq!(
        rig.leaf_copy(leaf).map(|copy| copy.label),
        Some("sprig"),
        "made on the new leaf"
    );
}

/// **A shed source named again once its copy is gone is asked back.**
///
/// The copy of a shed branch is lost; a new holder naming the branch asks it
/// back, and once restored, the branch is made again.
#[test]
fn a_shed_source_named_again_without_its_copy_is_asked_back() {
    let mut rig = Rig::new();
    let (branch, leaf) = (AssetUUID::new(), AssetUUID::new());
    rig.land_leaf(leaf, "twig");
    rig.land_branch(branch, "oak", &[leaf]);
    rig.name(branch);
    rig.frames(2);
    assert!(
        rig.branch_copy(branch).is_some(),
        "the premise: the branch is made"
    );
    let value = shed_branch(&rig, branch);
    rig.store
        .store::<BranchCopy>()
        .write_recovered()
        .remove(&branch);

    rig.name(branch);
    rig.frame();

    assert_eq!(
        rig.store.ledger::<Restores>().take(),
        vec![(branch, BRANCH)],
        "named again without its copy, the shed branch is asked back"
    );

    restore_branch(&rig, branch, value);
    rig.frames(2);

    assert_eq!(
        rig.branch_copy(branch).map(|copy| copy.label),
        Some("oak"),
        "restored, the branch is made again"
    );
}
