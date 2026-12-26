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

//! What a check refuses of a merge: what the merge broke, and only that.

use khora_core::problems::ProblemSeverity;
use khora_macros::Component;

use super::*;
use crate::ecs::{FieldProblem, Transform};

/// A rope between two entities, which cannot be the same.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Spatial, check = SheetRope::check)]
struct SheetRope {
    from: Option<EntityId>,
    to: Option<EntityId>,
}

impl SheetRope {
    fn check(&self) -> Vec<FieldProblem> {
        problem(
            self.from.is_some() && self.from == self.to,
            "to",
            "a rope cannot tie an entity to itself",
        )
    }
}

/// A span whose ends are in order; a small move of either is none.
#[derive(Debug, Clone, Copy, PartialEq, Default, Component)]
#[component(domain = Spatial, check = SheetSpan::check)]
struct SheetSpan {
    #[component(tolerance = 0.1)]
    least: f32,
    #[component(tolerance = 0.1)]
    greatest: f32,
}

impl SheetSpan {
    fn check(&self) -> Vec<FieldProblem> {
        problem(
            self.greatest < self.least,
            "greatest",
            "the ends are out of order",
        )
    }
}

/// The problem of `field`, when it `holds`.
fn problem(holds: bool, field: &'static str, message: &str) -> Vec<FieldProblem> {
    let found = holds.then(|| FieldProblem {
        field,
        severity: ProblemSeverity::Error,
        message: message.to_owned(),
    });
    found.into_iter().collect()
}

/// Entities 1 to 4, and a rope on 5 from and to the ones given.
fn roped(from: Option<u64>, to: Option<u64>) -> SceneRecord {
    level(|world| {
        for n in 1..=4 {
            place(world, n, Transform::identity());
        }
        let [from, to] = [from, to].map(|end| end.map(|n| at(world, n)));
        place(world, 5, SheetRope { from, to });
    })
}

/// The player ties one end to 1, the level the other to 2: a rope both made, and sound.
#[test]
fn a_check_never_takes_two_entities_for_one() {
    let below = roped(None, None);
    let (merged, report) = laid(&below, &roped(Some(1), None), &roped(None, Some(2)));
    assert_same_world(&merged, &roped(Some(1), Some(2)));
    assert_eq!(report, []);
}

/// The player ties one end to 3, and so does the level the other: a rope
/// neither has, tied to one entity.
#[test]
fn a_check_that_compares_entities_refuses_the_merge_that_breaks_it() {
    let below = roped(Some(1), Some(2));
    let now = roped(Some(3), Some(2));
    let (merged, report) = laid(&below, &now, &roped(Some(1), Some(3)));
    assert_same_world(&merged, &now);
    assert_eq!(
        report,
        [entry(5, "SheetRope", "", ReportKind::MergeRefused)]
    );
}

/// A move under the tolerance is left out: with the level's value in its
/// place the other end is out of order. The level did not move, so nothing was
/// merged, and there is nothing to refuse.
#[test]
fn a_level_that_did_not_move_refuses_nothing() {
    let below = level(|world| {
        let span = SheetSpan {
            least: 1.0,
            greatest: 1.2,
        };
        place(world, 1, span);
    });
    let now = with::<SheetSpan>(&below, 1, |span| {
        *span = SheetSpan {
            least: 0.95,
            greatest: 0.97,
        }
    });
    let (merged, report) = laid(&below, &now, &below);
    assert_same_world(&merged, &now);
    assert_eq!(report, []);
}

/// The player moved one end, and nudged the other by less than its tolerance:
/// that is no move, so the level's correction of it reaches them.
#[test]
fn a_nudge_never_holds_back_a_patch_of_a_checked_component() {
    let below = level(|world| {
        let span = SheetSpan {
            least: 1.0,
            greatest: 2.0,
        };
        place(world, 1, span);
    });
    let now = with::<SheetSpan>(&below, 1, |span| {
        *span = SheetSpan {
            least: 1.05,
            greatest: 9.0,
        }
    });
    let today = with::<SheetSpan>(&below, 1, |span| span.least = -5.0);
    let (merged, report) = laid(&below, &now, &today);
    let span = SheetSpan {
        least: -5.0,
        greatest: 9.0,
    };
    assert_eq!(value::<SheetSpan>(&merged, 1), Some(span));
    assert_eq!(report, []);
}
