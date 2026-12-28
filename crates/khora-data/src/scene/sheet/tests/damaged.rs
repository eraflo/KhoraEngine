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

//! A sheet read from a damaged file says nothing sensible, and never panics.

use super::fixtures::SheetPurse;
use super::*;
use crate::ecs::{Camera, Name, Transform};
use crate::scene::sheet::{ChildOrder, Digest, LeafPath, LeafStep, Placed};
use crate::tests::rng::Rng;

/// A small tree, and what a player made of it: every part of the sheet is filled.
fn sides() -> (SceneRecord, SceneRecord) {
    let below = level(|world| {
        for n in 1..=6 {
            place(
                world,
                n,
                (
                    Transform::identity(),
                    SheetPurse::default(),
                    Camera::default(),
                ),
            );
        }
        for (child, parent) in [(2, 1), (3, 1), (4, 2)] {
            let (child, parent) = (at(world, child), at(world, parent));
            assert!(world.set_parent(child, Some(parent)));
        }
    });
    let now = edited(&below, |world| {
        let made = place(world, 9, Name::new("made"));
        let [first, third, fourth, fifth, sixth] = [1, 3, 4, 5, 6].map(|n| at(world, n));
        assert!(world.set_parent(made, Some(first)));
        assert!(world.set_parent(fourth, Some(third)));
        world
            .add_component(first, Name::new("given"))
            .expect("it had none");
        world
            .remove_component::<Camera>(third)
            .expect("it held one");
        assert!(world.despawn(sixth));
        let purse = SheetPurse {
            coins: 5,
            ..SheetPurse::default()
        };
        assert!(world.set_component(fifth, purse));
        let camera = Camera {
            z_near: 2.0,
            ..Camera::default()
        };
        assert!(world.set_component(fifth, camera));
    });
    (below, now)
}

/// Damages one part of `sheet`.
fn damage(rng: &mut Rng, sheet: &mut Sheet) {
    let any = id(1 + rng.below(10) as u64);
    let column = rng.below(sheet.traits.len().max(1));
    let column = sheet.traits.get_mut(column);
    match (rng.below(16), column) {
        (0, Some(column)) => drop(column.values.pop()),
        (1, Some(column)) => drop(column.below.pop()),
        (2, Some(column)) => drop(column.was.pop()),
        (3, Some(column)) => drop(column.rows.pop()),
        (4, Some(column)) => column.rows.push(any),
        (5, Some(column)) => {
            column.rows.extend(column.rows.clone());
            column.below.extend(column.below.clone());
            column.values.extend(column.values.clone());
        }
        (6, Some(column)) => column.below = vec![Digest([0; 16]); column.rows.len()],
        (7, Some(column)) => column.values = vec![Record::Unit; column.rows.len()],
        (8, Some(column)) => column.was = vec![Record::None; column.rows.len()],
        (9, Some(column)) => {
            let step = [
                LeafStep::Field("nowhere".to_owned()),
                LeafStep::Variant("Nothing".to_owned()),
            ][rng.below(2)]
            .clone();
            let LeafPath(steps) = &mut column.path;
            steps.insert(rng.below(steps.len() + 1), step);
        }
        (10, Some(column)) => {
            column.component = ["Nobody", "Parent", "Camera"][rng.below(3)].to_owned()
        }
        (11, _) => sheet.erased.extend([any, any]),
        (12, _) => sheet.drawn.entities.extend([any, any]),
        (13, _) => sheet.added.entities.push(any),
        (14, _) => sheet.witnesses.pages.clear(),
        _ => {
            let order = ChildOrder {
                parent: (rng.below(2) == 0).then_some(any),
                placed: (0..6)
                    .map(|_| Placed {
                        child: id(1 + rng.below(10) as u64),
                        after: (rng.below(4) > 0).then(|| id(1 + rng.below(10) as u64)),
                        before: (rng.below(2) > 0).then(|| id(1 + rng.below(10) as u64)),
                    })
                    .collect(),
            };
            sheet.orders.extend([order.clone(), order]);
        }
    }
}

/// Whatever is wrong with the sheet, each entity comes back once, at most.
#[test]
fn a_damaged_sheet_never_panics() {
    let (below, now) = sides();
    let sheet = Sheet::between(&below, &now);
    for seed in 1..=2_000 {
        let mut rng = Rng::new(seed);
        let mut damaged = sheet.clone();
        for _ in 0..=rng.below(6) {
            damage(&mut rng, &mut damaged);
        }
        let (merged, _) = damaged.over([&below, &now][rng.below(2)]);
        let once: HashSet<PersistentId> = merged.entities.iter().copied().collect();
        assert_eq!(once.len(), merged.entities.len(), "seed {seed}");
        for entity in &merged.entities {
            // Asserts it holds no component twice.
            components(&merged, *entity);
        }
    }
}
