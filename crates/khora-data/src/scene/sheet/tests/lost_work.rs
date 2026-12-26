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

//! What a merge cannot keep of the player's work is always said.

use super::*;
use crate::ecs::{Name, Transform};

/// The roots `1..=count`, each placed.
fn roots(count: u64) -> SceneRecord {
    level(|world| {
        for n in 1..=count {
            place(world, n, Transform::identity());
        }
    })
}

/// `record` with entity `n` hung under `parent`.
fn hung(record: &SceneRecord, n: u64, parent: u64) -> SceneRecord {
    edited(record, |world| {
        let (child, parent) = (at(world, n), at(world, parent));
        assert!(world.set_parent(child, Some(parent)));
    })
}

/// The player erases 1 and works on 2; the level hangs 2 from 1. Both go, and
/// what the player made or changed there is named, once each.
#[test]
fn work_that_goes_with_an_erased_entity_is_said() {
    let below = roots(3);
    let now = edited(&below, |world| {
        let (first, second) = (at(world, 1), at(world, 2));
        assert!(world.despawn(first));
        assert!(world.set_component(
            second,
            Transform::from_translation(khora_core::math::Vec3::X)
        ));
        world
            .add_component(second, Name::new("mine"))
            .expect("it had none");
        let made = place(world, 9, Transform::identity());
        assert!(world.set_parent(made, Some(second)));
    });
    let today = hung(
        &with::<Transform>(&below, 2, |pose| pose.scale.x = 2.0),
        2,
        1,
    );
    let (merged, mut report) = laid(&below, &now, &today);
    assert_eq!(merged.entities, [id(3)]);
    report.sort_by_key(|entry| entry.entity);
    let lost = |n| entry(n, "", "", ReportKind::RemovedFromScene);
    assert_eq!(report, [lost(2), lost(9)]);
}

/// The level gained an entity of the identity the player's has: the player's
/// is kept, whole, and said.
#[test]
fn an_entity_both_sides_made_is_the_sheets() {
    let below = roots(1);
    let made = |name: &str| {
        edited(&below, |world| {
            place(world, 9, Name::new(name));
        })
    };
    let (merged, report) = laid(&below, &made("player"), &made("level"));
    assert_same_world(&merged, &made("player"));
    assert_eq!(report, [entry(9, "", "", ReportKind::BothChanged)]);
    assert!(report[0].to_string().contains("both made this entity"));

    let (merged, report) = laid(&below, &made("one"), &made("one"));
    assert_same_world(&merged, &made("one"));
    assert_eq!(report, [], "the same entity from both sides");
}

/// The level hung 2 from 1, the player hangs it from 3, the level made it a
/// root since: a root is a place, not a value gone, so the player's stands.
#[test]
fn a_move_stands_over_a_level_that_made_the_entity_a_root() {
    let below = hung(&roots(3), 2, 1);
    let now = hung(&below, 2, 3);
    let (merged, report) = laid(&below, &now, &roots(3));
    assert_eq!(parent(&merged, id(2)), Some(id(3)));
    assert_eq!(report, [entry(2, "Parent", "", ReportKind::BothChanged)]);
    let of = |record| components(record, id(2))["Parent"].clone();
    assert_eq!(of(&merged), of(&now));
}

/// A rotation a script stretched turns nothing more, and is another value.
#[test]
fn a_rotation_of_another_length_is_written() {
    let below = roots(1);
    let now = with::<Transform>(&below, 1, |pose| pose.rotation.w = 5.0);
    assert_same_world(&laid(&below, &now, &below).0, &now);
}

/// The level removed what the player hung something from: the player's stays, a root.
#[test]
fn what_hung_from_an_entity_the_level_removed_is_a_root() {
    let below = roots(2);
    let now = hung(&below, 2, 1);
    let today = edited(&below, |world| {
        let first = at(world, 1);
        assert!(world.despawn(first));
    });
    let (merged, report) = laid(&below, &now, &today);
    assert_eq!(merged.entities, [id(2)]);
    assert_eq!(report, []);
}
