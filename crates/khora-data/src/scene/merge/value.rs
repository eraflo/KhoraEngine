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

//! One component merged: what each side moved in it, value by value.

use super::sheet_parts::Trait;
use super::MergeConflictKind;
use crate::scene::component_registration::registration_named;
use crate::scene::declared::DeclaredRecord;
use crate::scene::record::{same, Digest, Record};
use crate::scene::sheet::{is_broken, leaf_mut, walk, LeafPath, Merging, Rules, PARENT};

/// What a merge could not settle in one component: where, and what happened there.
pub(super) type Said = Vec<(LeafPath, MergeConflictKind)>;

/// Merges a component `ours` and `theirs` may hold, take off or give, from what `base` held.
///
/// `declared` are the merged declarations of the components scripts declare.
pub(super) fn merge_held(
    name: &str,
    [base, ours, theirs]: [Option<&Record>; 3],
    declared: &[DeclaredRecord],
) -> (Option<Record>, Said) {
    if same_held(ours, theirs) || same_held(base, theirs) {
        return (ours.cloned(), Said::new());
    }
    if same_held(base, ours) {
        return (theirs.cloned(), Said::new());
    }
    let whole = |kind| vec![(LeafPath::default(), kind)];
    let both = || whole(MergeConflictKind::BothChanged);
    match (base, ours, theirs) {
        (Some(base), Some(ours), Some(theirs)) => {
            let (merged, said) = merge_component(name, [base, ours, theirs], declared);
            (Some(merged), said)
        }
        (None, Some(_), Some(_)) => (ours.cloned(), both()),
        // No parent is a place too: hung elsewhere by one, among the roots by the other.
        _ if name == PARENT => (ours.cloned(), both()),
        (_, None, _) => (theirs.cloned(), whole(MergeConflictKind::TakenOffByOurs)),
        (_, _, None) => (ours.cloned(), whole(MergeConflictKind::TakenOffByTheirs)),
    }
}

/// Returns whether both hold the same value, or neither holds one.
pub(super) fn same_held(a: Option<&Record>, b: Option<&Record>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => same(a, b),
        (None, None) => true,
        _ => false,
    }
}

/// Merges the component `name` both sides changed, ours whole when its check refuses the two together.
fn merge_component(
    name: &str,
    [base, ours, theirs]: [&Record; 3],
    declared: &[DeclaredRecord],
) -> (Record, Said) {
    let registration = registration_named(name);
    let (merged, said) = merge_leaves(Rules::of(name, declared), base, ours, theirs);
    let is_refused = registration
        .filter(|registration| registration.check.is_some())
        .is_some_and(|registration| is_broken(registration, &merged, [ours, theirs]));
    if is_refused {
        let refused = vec![(LeafPath::default(), MergeConflictKind::Refused)];
        return (ours.clone(), refused);
    }
    (merged, said)
}

/// A value one side moved.
struct Move<'r> {
    path: LeafPath,
    was: &'r Record,
    held: &'r Record,
}

fn merge_leaves(rules: Rules<'_>, base: &Record, ours: &Record, theirs: &Record) -> (Record, Said) {
    let by_ours = moves(rules, base, ours);
    let by_theirs = moves(rules, base, theirs);
    let mut merged = theirs.clone();
    let mut said: Said = Vec::new();
    for our in &by_ours {
        let mut met = by_theirs.iter();
        let met = met.find(|their| overlap(&our.path, &their.path));
        let (path, value, is_settled) = match met {
            None => (&our.path, our.held.clone(), true),
            Some(their) if their.path == our.path => {
                let (value, is_settled) =
                    settle(rules, &our.path, Some(our.was), our.held, their.held);
                (&our.path, value, is_settled)
            }
            // One of the two changed the shape the other moved a value in.
            Some(their) => {
                let above = if our.path.0.len() < their.path.0.len() {
                    &our.path
                } else {
                    &their.path
                };
                let mut ours = ours.clone();
                let Some(value) = leaf_mut(&mut ours, above) else {
                    continue;
                };
                (above, value.clone(), false)
            }
        };
        if let Some(leaf) = leaf_mut(&mut merged, path) {
            *leaf = value;
        }
        if !is_settled && !said.iter().any(|(known, _)| known == path) {
            said.push((path.clone(), MergeConflictKind::BothChanged));
        }
    }
    (merged, said)
}

fn moves<'r>(rules: Rules<'_>, base: &'r Record, side: &'r Record) -> Vec<Move<'r>> {
    let mut moves = Vec::new();
    walk(rules, base, side, &mut |path, was, held| {
        moves.push(Move {
            path: path.clone(),
            was,
            held,
        });
    });
    moves
}

/// Returns whether one of the two paths is, or is inside, the other.
pub(super) fn overlap(a: &LeafPath, b: &LeafPath) -> bool {
    a.0.starts_with(&b.0) || b.0.starts_with(&a.0)
}

/// Returns the value `moved` left, as if moved from what `onto` was moved from.
///
/// The two may have read two stamps: a rule that computes counts from one of them.
/// `None` when that takes a former value a file does not hold.
pub(super) fn moved_onto(rules: Rules<'_>, moved: &Trait<'_>, onto: &Trait<'_>) -> Option<Record> {
    let merging = Merging::of(rules, moved.path, moved.value);
    if moved.below == onto.below || !merging.needs_the_former() {
        return Some(moved.value.clone());
    }
    let (value, disagrees) = merging.merged(Some(moved.was?), moved.value, onto.was?);
    (!disagrees).then_some(value)
}

/// Returns the value two moves of one leaf make, and whether it settles both.
///
/// Settled only when it is the same whoever merges; otherwise ours where they disagree.
pub(super) fn settle(
    rules: Rules<'_>,
    path: &LeafPath,
    was: Option<&Record>,
    ours: &Record,
    theirs: &Record,
) -> (Record, bool) {
    if same(ours, theirs) {
        return (ours.clone(), true);
    }
    let merging = Merging::of(rules, path, ours);
    let (here, here_disagrees) = merging.merged(was, ours, theirs);
    let (there, there_disagrees) = merging.merged(was, theirs, ours);
    if here_disagrees || there_disagrees {
        // Ours where the two disagree, and in a list what each did elsewhere.
        let is_list = merging == Merging::Parts;
        return (if is_list { here } else { ours.clone() }, false);
    }
    if same(&here, &there) {
        return (here, true);
    }
    // The sum of two moves, rounded one way or the other; two lists that add at one place.
    if matches!(merging, Merging::Relative(_) | Merging::Parts) {
        let is_first = Digest::of(&here) < Digest::of(&there);
        return (if is_first { here } else { there }, true);
    }
    (ours.clone(), false)
}
