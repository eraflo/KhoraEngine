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

//! What the runner holds: no source, once its copy is made.

use super::*;

/// **A made copy keeps no source alive.**
///
/// A branch and the leaf it depends on are made; both sources then leave
/// the store. Neither their copies nor what the runner keeps about them
/// hold a source: each is freed at once, and stays freed after a frame and
/// a maintenance.
#[test]
fn a_made_copy_keeps_no_source_alive() {
    let mut rig = Rig::new();
    let oak = AssetUUID::new_v5("branches/oak");
    let acorn = AssetUUID::new_v5("leaves/acorn");
    rig.name(oak);
    let leaf_alive = rig.land_leaf(acorn, "acorn");
    let branch_alive = rig.land_branch(oak, "oak", &[acorn]);
    rig.frames(3);
    assert!(
        rig.branch_copy(oak).is_some() && rig.leaf_copy(acorn).is_some(),
        "the premise: the branch and its leaf are made"
    );

    rig.remove_branch(oak);
    rig.remove_leaf(acorn);
    assert_eq!(
        Arc::strong_count(&branch_alive),
        1,
        "the branch's source dropped from the store is freed"
    );
    assert_eq!(
        Arc::strong_count(&leaf_alive),
        1,
        "the leaf's source dropped from the store is freed"
    );

    rig.frame();
    rig.maintenance();
    assert_eq!(Arc::strong_count(&branch_alive), 1, "still freed");
    assert_eq!(Arc::strong_count(&leaf_alive), 1, "still freed");
}
