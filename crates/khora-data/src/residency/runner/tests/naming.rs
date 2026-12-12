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

//! What is named: a source named again after its copy was evicted, and the resyncs.

use super::*;

/// **A copy evicted, then named again, is made again the same frame.**
///
/// Its last entity goes and the maintenance evicts the copy; the source
/// stays in the store and does not arrive again. The frame an entity names
/// it again, the changed reference alone brings it back.
#[test]
fn a_copy_evicted_then_named_again_is_made_again_the_same_frame() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    let naming = rig.name(oak);
    rig.land_branch(oak, "oak", &[]);
    rig.frame();
    let Some(first) = rig.branch_copy(oak) else {
        panic!("the premise: the landed source has its copy");
    };

    rig.world.despawn(naming);
    rig.maintenance();
    assert_eq!(rig.branch_copy(oak), None, "the premise: evicted");
    assert_eq!(rig.bench().released(Branch::NAME), vec![first]);

    rig.name(oak);
    rig.frame();
    assert!(
        rig.branch_copy(oak).is_some(),
        "named again, the stored source is made again that frame"
    );
    assert_eq!(rig.bench().attempts_of("oak"), 2, "made once more");
}

/// **A resync makes every named stored source, and drops the copies without a source.**
///
/// The runner's first read of the store is a resync: what is named is made,
/// a stored source nothing names is not. A later resync (more arrivals than
/// the journal keeps) takes off the copy whose source went, and leaves a
/// current copy alone.
#[test]
fn a_resync_makes_every_named_stored_source_and_drops_copies_without_source() {
    let mut rig = Rig::new();
    let [oak, elm, ash, busy] = [
        "branches/oak",
        "branches/elm",
        "branches/ash",
        "branches/busy",
    ]
    .map(AssetUUID::new_v5);
    rig.land_branch(oak, "oak", &[]);
    rig.land_branch(elm, "elm", &[]);
    rig.land_branch(ash, "ash", &[]);
    rig.name(oak);
    rig.name(elm);

    rig.frame();
    let (Some(oak_copy), Some(_)) = (rig.branch_copy(oak), rig.branch_copy(elm)) else {
        panic!("every named stored source is made by the resync");
    };
    assert_eq!(
        rig.branch_copy(ash),
        None,
        "a stored source nothing names is not made by the resync"
    );

    rig.remove_branch(oak);
    rig.overflow_branches(busy);
    rig.frame();

    assert_eq!(
        rig.branch_copy(oak),
        None,
        "a held copy whose source went is dropped by the resync"
    );
    assert_eq!(rig.bench().attempts_of("elm"), 1, "a current copy is kept");
    assert_eq!(rig.branch_copy(ash), None, "still nothing names it");
    rig.maintenance();
    assert_eq!(
        rig.bench().released(Branch::NAME),
        vec![oak_copy],
        "the dropped copy is released at maintenance"
    );
}

/// **A resync makes no copy the eviction freed while nothing named it.**
///
/// The source stays in the store and nothing names it any more: the copy
/// the eviction freed is not made again by a later resync.
#[test]
fn a_resync_makes_no_copy_the_eviction_freed_while_unnamed() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    let busy = AssetUUID::new_v5("branches/busy");
    let naming = rig.name(oak);
    rig.land_branch(oak, "oak", &[]);
    rig.frame();
    assert!(rig.branch_copy(oak).is_some(), "the premise: made");
    rig.world.despawn(naming);
    rig.maintenance();
    assert_eq!(rig.branch_copy(oak), None, "the premise: evicted");

    rig.overflow_branches(busy);
    rig.frame();

    assert_eq!(
        rig.branch_copy(oak),
        None,
        "a source nothing names is not made again by the resync"
    );
    assert_eq!(rig.bench().attempts_of("oak"), 1, "no make was tried");
}

/// **A copy evicted, then named again by a resource, is made again.**
///
/// A resource names the branch; it goes and the maintenance evicts the copy.
/// The resource comes back naming it: the source, still stored, is made again,
/// though no component was written and nothing arrived.
#[test]
fn a_copy_evicted_then_named_again_by_a_resource_is_made_again() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    rig.runtime
        .resources
        .insert(Grove(vec![AssetRef::Asset(oak)]));
    rig.land_branch(oak, "oak", &[]);
    rig.frame();
    let Some(first) = rig.branch_copy(oak) else {
        panic!("the premise: the landed source has its copy");
    };

    rig.runtime.resources.remove::<Grove>();
    rig.maintenance();
    assert_eq!(rig.branch_copy(oak), None, "the premise: evicted");
    assert_eq!(rig.bench().released(Branch::NAME), vec![first]);

    rig.runtime
        .resources
        .insert(Grove(vec![AssetRef::Asset(oak)]));
    rig.frames(3);
    assert!(
        rig.branch_copy(oak).is_some(),
        "named again by a resource, the stored source is made again"
    );
}

/// **A stored source nothing named at the resync is made once something names it.**
///
/// The runner's first read is a resync: the stored source nothing names is
/// not made. An entity then names it: its copy is made, though it was never
/// evicted and nothing arrived.
#[test]
fn a_stored_source_nothing_named_at_the_resync_is_made_once_named() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    rig.land_branch(oak, "oak", &[]);
    rig.frame();
    assert_eq!(rig.branch_copy(oak), None, "the premise: not made unnamed");

    rig.name(oak);
    rig.frames(3);
    assert!(
        rig.branch_copy(oak).is_some(),
        "named after the resync, the stored source is made"
    );
}
