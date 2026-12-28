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

//! Which entities a merge keeps, and whose they are.

use std::collections::{HashMap, HashSet};

use khora_core::ecs::PersistentId;

use super::side::{Body, Side};
use super::MergeConflictKind;

/// Whose an entity of the merged scene is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Whose {
    /// Both sides have it.
    Both,
    /// Ours alone has it.
    Ours,
    /// Theirs alone has it.
    Theirs,
}

/// Returns the entities kept, and the conflicts of those one side erased and the other changed.
pub(super) fn fates(
    base: &Side<'_>,
    ours: &Side<'_>,
    theirs: &Side<'_>,
) -> (
    HashMap<PersistentId, Whose>,
    Vec<(PersistentId, MergeConflictKind)>,
) {
    let mut fates = HashMap::new();
    for id in &ours.record.entities {
        if theirs.holds(*id) {
            fates.insert(*id, Whose::Both);
        } else if !base.holds(*id) {
            fates.insert(*id, Whose::Ours);
        }
    }
    for id in &theirs.record.entities {
        if !ours.holds(*id) && !base.holds(*id) {
            fates.insert(*id, Whose::Theirs);
        }
    }
    let mut conflicts = Vec::new();
    for (eraser, other, whose, kind) in [
        (ours, theirs, Whose::Theirs, MergeConflictKind::ErasedByOurs),
        (theirs, ours, Whose::Ours, MergeConflictKind::ErasedByTheirs),
    ] {
        let kept = kept(base, eraser, other);
        fates.extend(kept.all.into_iter().map(|id| (id, whose)));
        conflicts.extend(kept.tops.into_iter().map(|id| (id, kind)));
    }
    (fates, conflicts)
}

/// The entities one side erased that the merge keeps.
struct Kept {
    all: HashSet<PersistentId>,
    /// Those no other of them is above.
    tops: Vec<PersistentId>,
}

/// Returns what `eraser` erased of `base` and `other` changed: whole subtrees, as `other` has them.
fn kept(base: &Side<'_>, eraser: &Side<'_>, other: &Side<'_>) -> Kept {
    let erased = base.record.entities.iter().copied();
    let erased: Vec<PersistentId> = erased.filter(|id| !eraser.holds(*id)).collect();
    let gone: HashSet<PersistentId> = erased.iter().copied().collect();
    let is_imprint = |id: PersistentId| matches!(base.body(id), Some(Body::Imprint(_)));
    // Hung from a member of an imprint, which only the stamp could name.
    let is_adrift =
        |id: PersistentId| (base.parents.get(&id)).is_some_and(|parent| !base.holds(*parent));
    let top_of = |id: PersistentId| {
        let mut seen = HashSet::from([id]);
        let mut top = id;
        while let Some(above) = base.parents.get(&top).filter(|above| gone.contains(above)) {
            if !seen.insert(*above) {
                break;
            }
            top = *above;
        }
        top
    };
    let tops: HashMap<PersistentId, PersistentId> =
        erased.iter().map(|id| (*id, top_of(*id))).collect();

    let mut touched: HashSet<PersistentId> = HashSet::new();
    for id in &erased {
        let is_changed = match (base.body(*id), other.body(*id)) {
            (Some(was), Some(now)) => !was.is_but_for_order(now),
            _ => false,
        };
        if is_changed {
            touched.insert(tops[id]);
        }
    }
    for (id, parent) in &other.parents {
        if gone.contains(parent) && base.parents.get(id) != Some(parent) {
            touched.insert(tops[parent]);
        }
    }
    // What was adrift may have hung from any imprint erased with it: they stay together.
    if erased.iter().any(|id| is_adrift(*id)) {
        let joined = erased
            .iter()
            .filter(|id| is_adrift(**id) || is_imprint(**id));
        let joined: HashSet<PersistentId> = joined.map(|id| tops[id]).collect();
        if touched.iter().any(|top| joined.contains(top)) {
            touched.extend(joined);
        }
    }

    let all: HashSet<PersistentId> = erased
        .iter()
        .filter(|id| other.holds(**id) && touched.contains(&tops[id]))
        .copied()
        .collect();
    // With a single imprint it is known to be that one's, which tells its return: else each does.
    let known = match base.record.imprints.as_slice() {
        [only] if all.contains(&only.root) => Some(tops[&only.root]),
        _ => None,
    };
    let is_top = |id: &PersistentId| {
        all.contains(id)
            && !(base.parents.get(id)).is_some_and(|parent| all.contains(parent))
            && !(is_adrift(*id) && known.is_some_and(|top| top != *id))
    };
    let tops = erased.iter().filter(|id| is_top(id)).copied().collect();
    Kept { all, tops }
}
