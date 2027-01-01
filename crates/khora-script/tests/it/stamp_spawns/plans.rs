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

//! What the compiler records of each `Spawn`: the patches it writes, and what
//! a fault calls its stamp.

use super::*;
use crate::support::build_with_engine;

/// The patches at `indices` in `program`, each as its component and fields.
fn written<'p>(program: &'p Program, indices: &[u32]) -> Vec<(&'p str, Vec<&'p str>)> {
    indices
        .iter()
        .map(|&index| {
            let patch = &program.patches[index as usize];
            (
                patch.component.as_str(),
                patch.fields.iter().map(String::as_str).collect(),
            )
        })
        .collect()
}

/// **Each spawn is recorded in the order written**, with the patches of its
/// own components and the name of its stamp: the one a variable has, and none
/// for a spawn at a position or a stamp another expression gives.
#[test]
fn a_spawn_is_recorded_with_its_patches_and_its_stamps_name() {
    let program = build_with_engine(
        ENGINE,
        "fn Stamp? Pick() { return null; }
         fn void Fire(Stamp bullet) {
             Spawn(Vec3(0.0, 0.0, 0.0), Health { current: 1 });
             Spawn(bullet, Collider { friction: 1.0 }, Health { current: 7, max: 10 },
                 at: Vec3(0.0, 0.0, 0.0));
             Spawn(Pick(), Collider { is_sensor: true }, at: Vec3(0.0, 0.0, 0.0));
         }",
    );

    let recorded: Vec<_> = program
        .spawns
        .iter()
        .map(|spawn| (written(&program, &spawn.patches), spawn.stamp.as_deref()))
        .collect();

    assert_eq!(
        recorded,
        vec![
            (vec![("Health", vec!["current"])], None),
            (
                vec![
                    ("Collider", vec!["friction"]),
                    ("Health", vec!["current", "max"]),
                ],
                Some("`bullet`"),
            ),
            (vec![("Collider", vec!["is_sensor"])], None),
        ]
    );
}

/// A spawn that writes no component is recorded too, with no patch.
#[test]
fn a_spawn_writing_no_component_is_recorded_with_no_patch() {
    let program = build_with_engine(
        ENGINE,
        "fn void Fire(Stamp bullet) {
             Spawn(Vec3(0.0, 0.0, 0.0));
             Spawn(bullet, at: Vec3(0.0, 0.0, 0.0));
         }",
    );

    let recorded: Vec<_> = program
        .spawns
        .iter()
        .map(|spawn| (spawn.patches.len(), spawn.stamp.as_deref()))
        .collect();

    assert_eq!(recorded, vec![(0, None), (0, Some("`bullet`"))]);
}
