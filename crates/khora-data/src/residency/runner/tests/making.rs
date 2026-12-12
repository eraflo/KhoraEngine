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

//! Making copies: once per source, again when it is replaced or was refused, and off when it goes.

use super::*;

/// **A landed source is made once, however many entities name it.**
///
/// Two entities name one uuid before its source lands. The frame it lands,
/// its copy is made under that uuid, once, and not again on a later frame.
#[test]
fn a_landed_source_is_made_once_for_every_entity_naming_it() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    rig.name(oak);
    rig.name(oak);
    rig.frame();

    rig.land_branch(oak, "oak", &[]);
    rig.frames(2);

    assert_eq!(
        rig.branch_copy(oak).map(|copy| copy.label),
        Some("oak"),
        "the copy under the uuid is made from the landed source"
    );
    assert_eq!(
        rig.bench().attempts_of("oak"),
        1,
        "one make for both entities, none on a later frame"
    );
}

/// **A replaced source is made again; the old copy is released at maintenance.**
///
/// The run that makes the new copy takes the old one out of the store but
/// does not release it: the frame's render may still read it. Replaced, it
/// is superseded, not retired; nothing was made with it, so the maintenance
/// after the frame releases it, through the residency's release.
#[test]
fn a_replaced_source_is_made_again_and_the_old_copy_released_at_maintenance() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    rig.name(oak);
    rig.land_branch(oak, "oak v1", &[]);
    rig.frame();
    let Some(first) = rig.branch_copy(oak) else {
        panic!("the premise: the landed source has its copy");
    };

    rig.land_branch(oak, "oak v2", &[]);
    rig.frame();

    let Some(second) = rig.branch_copy(oak) else {
        panic!("the replaced source has its copy under the same uuid");
    };
    assert_eq!(second.label, "oak v2", "made from the replacing source");
    assert_ne!(second.id, first.id, "a new copy, not the old one");
    assert!(
        rig.bench().released(Branch::NAME).is_empty(),
        "the old copy is not released during the run"
    );
    assert_eq!(
        rig.branch_ledger().superseded_count(),
        1,
        "the old copy, superseded, waits for the maintenance"
    );
    assert_eq!(
        rig.branch_ledger().retired_count(),
        0,
        "a replaced copy is not retired"
    );

    rig.maintenance();

    assert_eq!(
        rig.bench().released(Branch::NAME),
        vec![first],
        "the maintenance releases the old copy, and only it"
    );
    assert_eq!(rig.branch_ledger().superseded_count(), 0, "released once");
    assert_eq!(rig.branch_copy(oak), Some(second), "the new copy stays");
}

/// **A refused make is tried again on the next run; the store keeps the last good copy.**
///
/// Nothing arrives between the runs: the refusal alone brings the source
/// back. While the target refuses, the copy made before stays in the store
/// and is not released; once it accepts, the new copy replaces it.
#[test]
fn a_refused_make_is_tried_again_next_run_and_keeps_the_last_good_copy() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    rig.name(oak);
    rig.land_branch(oak, "oak v1", &[]);
    rig.frame();
    let Some(good) = rig.branch_copy(oak) else {
        panic!("the premise: the landed source has its copy");
    };

    rig.bench().refuse("oak v2");
    rig.land_branch(oak, "oak v2", &[]);
    rig.frame();
    assert_eq!(rig.bench().attempts_of("oak v2"), 1, "the make is tried");
    assert_eq!(
        rig.branch_copy(oak),
        Some(good),
        "the store keeps the last good copy"
    );

    rig.frame();
    assert_eq!(
        rig.bench().attempts_of("oak v2"),
        2,
        "the refused make is tried again on the next run"
    );
    rig.maintenance();
    assert!(
        rig.bench().released(Branch::NAME).is_empty(),
        "the last good copy, still named, is not released"
    );

    rig.bench().accept("oak v2");
    rig.frame();
    assert_eq!(
        rig.branch_copy(oak).map(|copy| copy.label),
        Some("oak v2"),
        "made once the target accepts"
    );
    rig.frame();
    assert_eq!(
        rig.bench().attempts_of("oak v2"),
        3,
        "a copy made is not tried again"
    );
    rig.maintenance();
    assert_eq!(
        rig.bench().released(Branch::NAME),
        vec![good],
        "the last good copy is released once replaced"
    );
}

/// **A source gone takes its copy off, and the copy is released.**
///
/// An entity still names the uuid: the copy leaves the store the run its
/// source goes, and is released at the next maintenance.
#[test]
fn a_source_gone_takes_its_copy_off_and_releases_it() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    rig.name(oak);
    rig.land_branch(oak, "oak", &[]);
    rig.frame();
    let Some(copy) = rig.branch_copy(oak) else {
        panic!("the premise: the landed source has its copy");
    };

    rig.remove_branch(oak);
    rig.frame();
    assert_eq!(
        rig.branch_copy(oak),
        None,
        "a copy whose source went leaves the store, though an entity names it"
    );
    assert!(
        rig.bench().released(Branch::NAME).is_empty(),
        "released after the frame's render, not during the run"
    );
    assert_eq!(rig.branch_ledger().retired_count(), 1);

    rig.maintenance();
    assert_eq!(
        rig.bench().released(Branch::NAME),
        vec![copy],
        "the copy taken off is released"
    );
    assert_eq!(rig.branch_ledger().retired_count(), 0);
}
