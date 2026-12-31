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

//! Hierarchies two sides moved: the loops they make together, and how large they get.

use std::time::{Duration, Instant};

use super::*;
use crate::ecs::Transform;
use crate::scene::record::EntityRef;
use crate::scene::sheet::hierarchy::{children_of, listed as in_capture_order, undo_loops};
use crate::scene::PageRecord;
use crate::tests::rng::Rng;

/// The record of entities that hold a `Parent` at most, each with what it hangs from.
fn hanging(parents: &[(u64, Option<u64>)]) -> SceneRecord {
    let ids: Vec<PersistentId> = parents.iter().map(|(child, _)| id(*child)).collect();
    let above: HashMap<PersistentId, PersistentId> = parents
        .iter()
        .filter_map(|(child, parent)| Some((id(*child), id((*parent)?))))
        .collect();
    let children = children_of(&ids, |child| above.get(&child).copied());
    let entities = in_capture_order(&ids, &children);
    let rows: Vec<PersistentId> = entities
        .iter()
        .filter(|entity| above.contains_key(entity))
        .copied()
        .collect();
    let held = |entity: &PersistentId| Record::Newtype {
        name: "SerializableParent".to_owned(),
        value: Box::new(Record::Entity(EntityRef::Id(above[entity]))),
    };
    SceneRecord {
        pages: vec![PageRecord {
            components: vec!["Parent".to_owned()],
            columns: vec![rows.iter().map(|it| held(it).into()).collect()],
            rows,
        }],
        entities,
        ..SceneRecord::default()
    }
}

/// Asserts every entity of `record` hangs, at the end of its chain, from a root.
#[track_caller]
fn assert_no_loop(record: &SceneRecord) {
    let reached = listed(&children(record));
    assert_eq!(reached.len(), record.entities.len(), "a loop: {record:?}");
}

/// The shortest of two runs of `sheet` over `today`.
fn time_over(sheet: &Sheet, today: &SceneRecord) -> Duration {
    let run = || {
        let start = Instant::now();
        std::hint::black_box(sheet.over(today));
        start.elapsed()
    };
    run().min(run())
}

/// Asserts `now`, laid over `today`, gives `expected` with `loops` moves undone, for a time of
/// the order of the one the same moves take where they make no loop.
///
/// The bound is far above what undoing a move costs, and far below what it
/// costs when each one goes over all the others again.
#[track_caller]
fn assert_undone_in_one_pass(
    below: &SceneRecord,
    now: &SceneRecord,
    today: &SceneRecord,
    (expected, loops): (&SceneRecord, u64),
) {
    let sheet = Sheet::between(below, now);
    let (merged, report) = sheet.over(today);
    assert!(merged.entities == expected.entities, "a move is not undone");
    assert_eq!(report.len() as u64, loops);

    let (kept, undone) = (time_over(&sheet, below), time_over(&sheet, today));
    assert!(
        undone < kept * 10,
        "{loops} moves: {kept:?} to keep them, {undone:?} to undo them"
    );
}

/// Both sides made entity 9. The player hung it from 1; the level hung 1 from it.
#[test]
fn an_entity_both_sides_made_closes_no_loop() {
    let below = level(|world| {
        place(world, 1, Transform::identity());
    });
    let now = edited(&below, |world| {
        let made = place(world, 9, Transform::identity());
        let first = at(world, 1);
        assert!(world.set_parent(made, Some(first)));
    });
    let today = edited(&below, |world| {
        let made = place(world, 9, Transform::identity());
        let first = at(world, 1);
        assert!(world.set_parent(first, Some(made)));
    });
    let (merged, _) = laid(&below, &now, &today);
    assert_no_loop(&merged);
}

/// Pairs of roots the player hangs one way and the level the other: each is a
/// loop of its own, undone without going over what was said of the others.
#[test]
fn many_loops_are_undone_in_one_pass() {
    const LOOPS: u64 = 8_000;
    let pairs = |hung: fn(u64) -> [Option<u64>; 2]| {
        let parents: Vec<_> = (0..LOOPS)
            .flat_map(|pair| {
                let first = 2 * pair + 1;
                let [of_first, of_second] = hung(first);
                [(first, of_first), (first + 1, of_second)]
            })
            .collect();
        hanging(&parents)
    };
    let today = pairs(|first| [None, Some(first)]);
    assert_undone_in_one_pass(
        &pairs(|_| [None, None]),
        &pairs(|first| [Some(first + 1), None]),
        &today,
        (&today, LOOPS),
    );
}

/// The level is one chain. The player hung every other link from the one under
/// it, and the first root from the chain's end: up from there, each move undone
/// leads to the next loop, without starting again from the end.
#[test]
fn the_loops_of_one_chain_are_undone_in_one_pass() {
    const LOOPS: u64 = 4_000;
    const FIRST: u64 = 2 * LOOPS + 1;
    let chain = |first: Option<u64>, hung: fn(u64) -> [Option<u64>; 2]| {
        let links = (1..=LOOPS).flat_map(|n| {
            let [of_odd, of_even] = hung(n);
            let of_odd = of_odd.filter(|parent| *parent < FIRST);
            [(2 * n - 1, of_odd), (2 * n, of_even)]
        });
        let parents: Vec<_> = std::iter::once((FIRST, first)).chain(links).collect();
        hanging(&parents)
    };
    let of_level = |n| [Some(2 * n + 2), Some(2 * n - 1)];
    assert_undone_in_one_pass(
        &chain(None, |_| [None, None]),
        &chain(Some(2), |n| [Some(2 * n), None]),
        &chain(None, of_level),
        (&chain(Some(2), of_level), LOOPS),
    );
}

/// The player destroyed what 2 hung from, and the level freed 2: it is a root
/// on both sides, and no place is in dispute.
#[test]
fn an_entity_both_sides_left_a_root_is_no_conflict() {
    let freed = level(|world| {
        for n in 1..=2 {
            place(world, n, Transform::identity());
        }
    });
    let below = edited(&freed, |world| {
        let (first, second) = (at(world, 1), at(world, 2));
        assert!(world.set_parent(second, Some(first)));
    });
    let now = edited(&below, |world| {
        let first = at(world, 1);
        assert!(world.despawn(first));
    });
    assert_eq!(parent(&now, id(2)), None);

    let (merged, report) = laid(&below, &now, &freed);
    assert_eq!(merged.entities, [id(2)]);
    assert_eq!(report, []);
}

/// Neither the depth nor the width of a hierarchy is bounded by the stack.
#[test]
fn a_deep_and_a_wide_hierarchy_are_merged() {
    const COUNT: u64 = 20_000;
    let of = |parent: &dyn Fn(u64) -> Option<u64>| {
        let parents: Vec<_> = (1..=COUNT).map(|n| (n, parent(n))).collect();
        hanging(&parents)
    };
    let down = of(&|n| (n > 1).then(|| n - 1));
    let up = of(&|n| (n < COUNT).then_some(n + 1));
    let flat = of(&|n| (n > 1).then_some(1));
    for (below, now) in [(&down, &up), (&down, &flat), (&flat, &down)] {
        let (merged, report) = laid(below, now, below);
        assert!(
            merged.entities == now.entities,
            "the hierarchy is the player's"
        );
        assert_eq!(report, []);
    }
}

/// Who hangs from whom, by the numbers the tests give entities.
type Above = HashMap<u64, u64>;

/// Undoes the loops `now` holds among `entities`, `moved` having hung elsewhere in
/// `former`: the entities undone, and who hangs from whom then.
fn undone(
    entities: &[u64],
    now: &[(u64, u64)],
    moved: &[u64],
    former: &[(u64, u64)],
) -> (Vec<u64>, Above) {
    let ids: Vec<PersistentId> = entities.iter().copied().map(id).collect();
    let former: HashMap<PersistentId, PersistentId> =
        former.iter().map(|(of, to)| (id(*of), id(*to))).collect();
    let mut parents = now.iter().map(|(of, to)| (id(*of), id(*to))).collect();
    let moved = moved.iter().copied().map(id).collect();
    let undone = undo_loops(&ids, &mut parents, moved, |of| former.get(&of).copied());
    let bits = PersistentId::to_bits;
    (
        undone.into_iter().map(bits).collect(),
        parents
            .into_iter()
            .map(|(of, to)| (bits(of), bits(to)))
            .collect(),
    )
}

/// Of a loop's moves, the first listed goes back, whichever entity the loop is met from.
#[test]
fn the_first_move_listed_is_the_one_undone() {
    // 1 is the root; 2 and 3 hung from it, and each was put under the other.
    let now = [(2, 3), (3, 2), (4, 3)];
    let former = [(2, 1), (3, 1), (4, 1)];
    for (entities, first, other) in [([1, 2, 3, 4], 2, 3), ([4, 1, 3, 2], 3, 2)] {
        let (undone, parents) = undone(&entities, &now, &[2, 3], &former);
        assert_eq!(undone, [first], "{entities:?}");
        assert_eq!(
            parents,
            Above::from([(first, 1), (other, first), (4, 3)]),
            "{entities:?}: the other move stands"
        );
    }
}

/// Only a move is undone: one off the loop stands, and so does what no one moved.
#[test]
fn only_a_move_on_the_loop_is_undone() {
    let now = [(2, 3), (3, 2), (4, 3)];
    let former = [(3, 1), (4, 1)];
    let (gone_back, parents) = undone(&[4, 2, 1, 3], &now, &[4, 3], &former);
    assert_eq!(gone_back, [3], "4 hangs from the loop, and is not on it");
    assert_eq!(parents, Above::from([(2, 3), (3, 1), (4, 3)]));

    // A loop that a damaged file holds is no one's move.
    let (gone_back, parents) = undone(&[1, 2, 3, 4], &now, &[4], &former);
    assert_eq!(gone_back, [0; 0]);
    assert_eq!(parents, now.into_iter().collect::<Above>());
}

/// An entity that hung from nothing is a root again, one hung from itself included.
#[test]
fn an_entity_that_had_no_parent_is_a_root_again() {
    let (gone_back, parents) = undone(&[1, 2], &[(1, 2), (2, 1)], &[1], &[(2, 1)]);
    assert_eq!(gone_back, [1]);
    assert_eq!(parents, Above::from([(2, 1)]));

    let (gone_back, parents) = undone(&[1], &[(1, 1)], &[1], &[]);
    assert_eq!(gone_back, [1]);
    assert_eq!(parents, Above::new());
}

/// Undone, a move can close another loop, through what was moved as well: that one is undone too.
#[test]
fn a_loop_an_undone_move_closes_is_undone() {
    // 2 goes back under 3, which was put under 4, which hangs from 2.
    let now = [(2, 5), (5, 2), (3, 4), (4, 2)];
    let former = [(2, 3), (3, 1)];
    let (gone_back, parents) = undone(&[1, 2, 3, 4, 5], &now, &[2, 3], &former);
    assert_eq!(gone_back, [2, 3]);
    assert_eq!(parents, Above::from([(2, 3), (5, 2), (3, 1), (4, 2)]));
}

/// Whatever was moved in a sound hierarchy, none of it is on a loop at the
/// end; what no one moved hangs where it did, each move stands or is undone once.
#[test]
fn moves_over_a_sound_hierarchy_leave_no_loop() {
    for seed in 1..=2_000 {
        let mut rng = Rng::new(seed);
        let count = 2 + rng.below(12) as u64;
        // Each hangs from one numbered lower, so nothing is on a loop.
        let mut former = Vec::new();
        for of in 2..=count {
            if rng.below(5) > 0 {
                former.push((of, 1 + rng.below(of as usize - 1) as u64));
            }
        }
        let mut now: Above = former.iter().copied().collect();
        let moved: Vec<u64> = (1..=count).filter(|_| rng.below(2) == 0).collect();
        for of in &moved {
            now.insert(*of, 1 + rng.below(count as usize) as u64);
        }
        let mut entities: Vec<u64> = (1..=count).collect();
        for at in 0..entities.len() {
            entities.swap(at, rng.below(count as usize));
        }

        let pairs: Vec<(u64, u64)> = now.iter().map(|(of, to)| (*of, *to)).collect();
        let (gone_back, parents) = undone(&entities, &pairs, &moved, &former);

        let former: Above = former.into_iter().collect();
        let once: HashSet<u64> = gone_back.iter().copied().collect();
        assert_eq!(once.len(), gone_back.len(), "seed {seed}: {gone_back:?}");
        assert!(gone_back.iter().all(|of| moved.contains(of)), "seed {seed}");
        for of in 1..=count {
            let expected = if once.contains(&of) { &former } else { &now };
            assert_eq!(parents.get(&of), expected.get(&of), "seed {seed}: {of}");
            let steps = std::iter::successors(Some(of), |at| parents.get(at).copied());
            assert!(
                steps.take(20).count() <= count as usize,
                "seed {seed}: {of}"
            );
        }
    }
}
