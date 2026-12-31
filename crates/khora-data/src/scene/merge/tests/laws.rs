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

//! What holds for any scene and any two edits of it, checked over random ones.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet};

use super::imprints::{shelf, stamp, with_imprint, Shelf};
use super::*;
use crate::scene::record::{same, Record};
use crate::scene::sheet::tests::laws::{
    for_each_case, random_edit, random_level, AUTHORS, PLAYERS,
};
use crate::scene::sheet::tests::{children, listed};
use crate::scene::{collapse, expand};
use crate::tests::rng::Rng;
use MergeConflictKind::{
    BothChanged, ErasedByOurs, ErasedByTheirs, Loop, Refused, TakenOffByOurs, TakenOffByTheirs,
};

/// Where the numbers of the imprints' roots start in a random scene.
const IMPRINTS: u64 = 500;

/// How many entities a tidy scene holds.
const TIDY: u64 = 8;

/// How many cases a law of scenes with imprints is checked on: each lays several out.
const LAID_CASES: u64 = 40;

/// Runs `law` on the first `cases` of [`for_each_case`].
fn for_some_cases(cases: u64, law: impl Fn(&mut Rng)) {
    let run = Cell::new(0);
    for_each_case(|rng| {
        if run.replace(run.get() + 1) < cases {
            law(rng);
        }
    });
}

/// A random scene, some of its roots imprints; `cameras` gives it one a merge may break.
fn random_scene(rng: &mut Rng, cameras: bool) -> SceneRecord {
    let mut scene = random_level(rng, cameras);
    for n in 0..rng.below(3) as u64 {
        scene = with_imprint(scene, IMPRINTS + n, stamp("crate"));
    }
    scene
}

/// `scene` once an author changed anything in it, its imprints' members included.
fn random_version(
    rng: &mut Rng,
    scene: &SceneRecord,
    first: u64,
    cameras: bool,
    shelf: &Shelf,
) -> SceneRecord {
    let laid = expand(scene, shelf).expect("the scene expands");
    let edited = random_edit(rng, &laid, first, cameras);
    collapse(&edited, shelf).expect("the scene collapses")
}

/// Whether `scene` opens.
fn opens(scene: &SceneRecord, shelf: &Shelf) -> bool {
    let laid = expand(scene, shelf);
    laid.is_ok_and(|laid| {
        let mut world = World::new();
        crate::scene::apply(&mut world, &laid, crate::scene::Identity::Keep).is_ok()
    })
}

/// Asserts `merge` opens as `expected` does, and links to the same stamps.
#[track_caller]
fn assert_gives(merge: &SceneMerge, expected: &SceneRecord, shelf: &Shelf) {
    assert_eq!(merge.conflicts, []);
    let links = |scene: &SceneRecord| {
        let links = scene.imprints.iter();
        links
            .map(|imprint| (imprint.root, imprint.stamp))
            .collect::<BTreeMap<_, _>>()
    };
    assert_eq!(links(&merge.record), links(expected));
    let [merged, expected] =
        [&merge.record, expected].map(|scene| expand(scene, shelf).expect("the scene expands"));
    assert_same_world(&merged, &expected);
}

#[test]
fn a_side_that_changed_nothing_gives_the_other() {
    let shelf = shelf();
    for_some_cases(LAID_CASES, |rng| {
        let base = random_scene(rng, true);
        let edit = random_version(rng, &base, PLAYERS, true, &shelf);
        assert_gives(&merged(&base, &edit, &base), &edit, &shelf);
        assert_gives(&merged(&base, &base, &edit), &edit, &shelf);
        assert_gives(&merged(&base, &edit, &edit), &edit, &shelf);
    });
}

/// One small change of a tidy scene, by the entity it is made on.
#[derive(Debug, Clone, Copy)]
struct Step {
    on: u64,
    kind: usize,
    value: usize,
    makes: u64,
}

/// How many kinds of [`Step`] change nothing but the entity they are on.
const LOCAL: usize = 7;

/// How many kinds of [`Step`] there are.
const ANY: usize = 10;

impl Step {
    /// Makes the change, or none where the entity is gone or the move would close a loop.
    fn make(self, world: &mut World) {
        let Some(entity) = world.entity_with_id(id(self.on)) else {
            return;
        };
        match self.kind {
            0 => {
                let name = ["a", "b", "c", "d"][self.value % 4];
                if !world.set_component(entity, Name::new(name)) {
                    let given = world.add_component(entity, Name::new(name));
                    given.expect("it had none");
                }
            }
            1 => change_on(world, entity, |held: &mut MergePurse| {
                held.coins += self.value as i64 + 1;
            }),
            2 => change_on(world, entity, |held: &mut MergePurse| {
                held.level = self.value as i32 + 2;
            }),
            3 => change_on(world, entity, |held: &mut MergeCreature| {
                held.form = MergeForm::Machine {
                    volts: self.value as i32,
                };
            }),
            4 => change_on(world, entity, |held: &mut MergePurse| {
                held.weight += [0.1, 0.3, 1.0e8][self.value % 3];
            }),
            // Refused when it holds none: nothing to take off.
            5 => drop(world.remove_component::<Name>(entity)),
            6 => {
                let made = place(world, self.makes, Name::new("made"));
                assert!(world.set_parent(made, Some(entity)));
            }
            7 => assert!(world.despawn_subtree(entity) > 0),
            8 => {
                let parent = id(self.value as u64 % TIDY + 1);
                let parent = world.entity_with_id(parent);
                world.set_parent(entity, parent);
            }
            _ => {
                let parent = world.get::<Parent>(entity).map(|parent| parent.0);
                assert!(world.set_parent(entity, None));
                assert!(world.set_parent(entity, parent));
            }
        }
    }
}

/// One to three steps of the first `kinds` kinds, on the entities `on` gives.
fn random_steps(
    rng: &mut Rng,
    kinds: usize,
    first: u64,
    on: impl Fn(&mut Rng) -> u64,
) -> Vec<Step> {
    (0..1 + rng.below(3) as u64)
        .map(|step| Step {
            on: on(rng),
            kind: rng.below(kinds),
            value: rng.below(12),
            makes: first + step,
        })
        .collect()
}

/// Eight entities hung two by two, each with a name, a purse and a shape.
fn tidy_scene() -> SceneRecord {
    level(|world| {
        for n in 1..=TIDY {
            let purse = MergePurse {
                weight: 0.1,
                ..MergePurse::default()
            };
            let held = (Name::new("start"), purse, MergeCreature::default());
            let entity = place(world, n, held);
            if n > 1 {
                let parent = at(world, n / 2);
                assert!(world.set_parent(entity, Some(parent)));
            }
        }
    })
}

/// `scene` once `steps` changed it.
fn stepped(scene: &SceneRecord, steps: &[Step]) -> SceneRecord {
    edited(scene, |world| {
        steps.iter().for_each(|step| step.make(world))
    })
}

/// Two authors on different entities never meet: both works are there, and nothing is told.
#[test]
fn edits_of_different_entities_never_conflict() {
    let base = tidy_scene();
    for_each_case(|rng| {
        let even = |rng: &mut Rng| 2 * (1 + rng.below(4) as u64);
        let one = random_steps(rng, LOCAL, PLAYERS, even);
        let other = random_steps(rng, LOCAL, AUTHORS, |rng| even(rng) - 1);
        let [ours, theirs] = [&one, &other].map(|steps| stepped(&base, steps));
        let both = stepped(&ours, &other);
        for (ours, theirs) in [(&ours, &theirs), (&theirs, &ours)] {
            let merge = merged(&base, ours, theirs);
            assert_eq!(merge.conflicts, [], "{one:?} / {other:?}");
            assert_same_world(&merge.record, &both);
        }
    });
}

/// Two people who each merge the other's branch end with one file, byte for byte.
#[test]
fn a_merge_does_not_depend_on_who_merges_when_nothing_conflicts() {
    let shelf = shelf();
    let agreed = Cell::new(0);
    let converges = |base: &SceneRecord, one: &SceneRecord, other: &SceneRecord| {
        let [here, there] = [merged(base, one, other), merged(base, other, one)];
        let quiet = here.conflicts.is_empty();
        assert_eq!(quiet, there.conflicts.is_empty(), "told on one side only");
        if quiet {
            assert!(
                bytes(&here.record) == bytes(&there.record),
                "two files, by who merges"
            );
        }
        quiet
    };
    let tidy = tidy_scene();
    for_each_case(|rng| {
        let any = |rng: &mut Rng| 1 + rng.below(TIDY as usize) as u64;
        let one = stepped(&tidy, &random_steps(rng, ANY, PLAYERS, any));
        let other = stepped(&tidy, &random_steps(rng, ANY, AUTHORS, any));
        agreed.set(agreed.get() + usize::from(converges(&tidy, &one, &other)));
    });
    assert!(agreed.get() >= 50, "{} cases agree", agreed.get());

    for_some_cases(LAID_CASES, |rng| {
        let base = random_scene(rng, true);
        let one = random_version(rng, &base, PLAYERS, true, &shelf);
        let other = random_version(rng, &base, AUTHORS, true, &shelf);
        converges(&base, &one, &other);
    });
}

/// Where the sides are swapped, the same places conflict, each seen from the other side.
///
/// But for loops: which moves close one depends on whose places stand. A refusal stands for
/// what it replaces, so where one side meets it only the component is compared.
#[test]
fn every_conflict_is_symmetric() {
    let met = RefCell::new(HashSet::new());
    for_each_case(|rng| {
        let base = random_level(rng, true);
        let ours = random_edit(rng, &base, PLAYERS, true);
        let theirs = random_edit(rng, &base, AUTHORS, true);
        let here = merged(&base, &ours, &theirs).conflicts;
        let there = merged(&base, &theirs, &ours).conflicts;
        met.borrow_mut()
            .extend(here.iter().map(|conflict| conflict.kind));

        let place = |conflict: &'_ MergeConflict| (conflict.entity, conflict.component.clone());
        let refused: HashSet<_> = (here.iter().chain(&there))
            .filter(|conflict| conflict.kind == Refused)
            .map(place)
            .collect();
        let told = |conflicts: &[MergeConflict], swapped: bool| -> HashSet<_> {
            conflicts
                .iter()
                .filter(|conflict| conflict.kind != Loop)
                .map(|conflict| {
                    let kind = if swapped {
                        mirrored(conflict.kind)
                    } else {
                        conflict.kind
                    };
                    let apart = !refused.contains(&place(conflict));
                    (
                        place(conflict),
                        apart.then(|| (conflict.path.clone(), kind)),
                    )
                })
                .collect()
        };
        assert_eq!(told(&here, false), told(&there, true));
        for (index, conflict) in here.iter().enumerate() {
            assert!(!here[..index].contains(conflict), "{conflict:?} twice");
        }
    });

    // The law says nothing of a disagreement no case holds.
    let met = met.into_inner();
    for kind in [
        BothChanged,
        ErasedByOurs,
        ErasedByTheirs,
        TakenOffByOurs,
        TakenOffByTheirs,
        Refused,
        Loop,
    ] {
        assert!(met.contains(&kind), "no case holds {kind:?}");
    }
}

/// Whatever two authors did, the merged scene opens: conflicts, imprints and all.
#[test]
fn a_merged_scene_loads() {
    let shelf = shelf();
    for_some_cases(LAID_CASES, |rng| {
        let base = random_scene(rng, true);
        let ours = random_version(rng, &base, PLAYERS, true, &shelf);
        let theirs = random_version(rng, &base, AUTHORS, true, &shelf);
        assert!(opens(&ours, &shelf) && opens(&theirs, &shelf));
        for (ours, theirs) in [(&ours, &theirs), (&theirs, &ours)] {
            let merge = merged(&base, ours, theirs);
            assert!(opens(&merge.record, &shelf), "{:?}", merge.conflicts);
            let mut seen = HashSet::new();
            let twice = merge.record.entities.iter().find(|id| !seen.insert(**id));
            assert_eq!(twice, None, "an entity listed twice");
        }
    });
}

/// The components of each entity of `record`, by name.
fn holdings(record: &SceneRecord) -> BTreeMap<PersistentId, BTreeMap<&str, &Record>> {
    let mut held: BTreeMap<_, BTreeMap<_, _>> = record
        .entities
        .iter()
        .map(|entity| (*entity, BTreeMap::new()))
        .collect();
    for page in &record.pages {
        for (name, column) in page.components.iter().zip(&page.columns) {
            for (entity, value) in page.rows.iter().zip(column) {
                held.entry(*entity)
                    .or_default()
                    .insert(name.as_str(), &**value);
            }
        }
    }
    held
}

fn alike(one: Option<&&Record>, other: Option<&&Record>) -> bool {
    match (one, other) {
        (Some(one), Some(other)) => same(one, other),
        (None, None) => true,
        _ => false,
    }
}

/// What one author alone did to a component is in the merge as they left it, conflicts or not.
#[test]
fn what_one_side_alone_changed_stands() {
    for_some_cases(100, |rng| {
        let base = random_level(rng, true);
        let ours = random_edit(rng, &base, PLAYERS, true);
        let theirs = random_edit(rng, &base, AUTHORS, true);
        let merge = merged(&base, &ours, &theirs);
        assert_eq!(merge.record.entities, listed(&children(&merge.record)));

        let merged = holdings(&merge.record);
        let [base, ours, theirs] = [&base, &ours, &theirs].map(holdings);
        let nothing = BTreeMap::new();
        for entity in ours.keys().chain(theirs.keys()) {
            let was = base.get(entity);
            let sides = [ours.get(entity), theirs.get(entity)];
            let changed = |side: &BTreeMap<&str, &Record>| {
                let was = was.unwrap_or(&nothing);
                let names = side.keys().chain(was.keys());
                let mut names = names.filter(|name| **name != "Parent");
                names.any(|name| !alike(side.get(name), was.get(name)))
            };
            // Erased by one side: there, as the other has it, if that one changed it.
            let expected = match sides {
                [Some(alone), None] | [None, Some(alone)] => {
                    if was.is_some() && !changed(alone) {
                        continue;
                    }
                    [Some(alone), Some(alone)]
                }
                both => both,
            };
            let held = merged.get(entity);
            let held = held.unwrap_or_else(|| panic!("{entity:?} is lost"));
            let [here, there] = expected.map(|side| side.unwrap_or(&nothing));
            let was = was.unwrap_or(&nothing);
            let names: HashSet<&str> = [here, there, was]
                .iter()
                .flat_map(|side| side.keys().copied())
                .filter(|name| *name != "Parent")
                .collect();
            for name in names {
                let [here, there, was] = [here, there, was].map(|side| side.get(name));
                let expected = if alike(here, there) || alike(there, was) {
                    here
                } else if alike(here, was) {
                    there
                } else {
                    // Both did: the rules of the component decide.
                    continue;
                };
                assert!(
                    alike(held.get(name), expected),
                    "{entity:?} `{name}`: {:?} for {expected:?}",
                    held.get(name)
                );
            }
        }
    });
}
