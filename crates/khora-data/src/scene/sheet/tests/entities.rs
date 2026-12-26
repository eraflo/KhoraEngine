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

//! Entities and components made, given, taken off and gone, on either side.

use khora_core::math::Vec3;

use super::fixtures::{SheetMark, SheetPurse};
use super::*;
use crate::ecs::{Light, Name, Transform};
use crate::scene::sheet::ChildOrder;

/// Three roots, each placed, named and lit.
fn three_roots() -> SceneRecord {
    level(|world| {
        for n in 1..=3 {
            let pose = Transform::from_translation(Vec3::new(n as f32, 0.0, 0.0));
            place(world, n, (pose, Name::new(format!("{n}")), Light::point()));
        }
    })
}

/// `record` with entity `n` and everything under it gone.
fn without(record: &SceneRecord, n: u64) -> SceneRecord {
    edited(record, |world| {
        let entity = at(world, n);
        assert!(world.despawn_subtree(entity) > 0);
    })
}

/// `record` with the component `T` taken off entity `n`.
fn stripped<T: Component>(record: &SceneRecord, n: u64) -> SceneRecord {
    edited(record, |world| {
        let entity = at(world, n);
        world.remove_component::<T>(entity).expect("it held one");
    })
}

/// `record` with `component` given to entity `n`.
fn given<T: Component>(record: &SceneRecord, n: u64, component: T) -> SceneRecord {
    edited(record, |world| {
        let entity = at(world, n);
        world.add_component(entity, component).expect("it had none");
    })
}

/// `record` with entity `n` hung under `parent`, `None` to make it a root.
fn hung(record: &SceneRecord, n: u64, parent: Option<u64>) -> SceneRecord {
    edited(record, |world| {
        let (child, parent) = (at(world, n), parent.map(|parent| at(world, parent)));
        assert!(world.set_parent(child, parent));
    })
}

/// Each kind of difference goes to its own part of the sheet.
#[test]
fn a_sheet_tells_made_given_taken_and_gone_apart() {
    let below = three_roots();
    let now = edited(&below, |world| {
        place(world, 9, (Transform::identity(), SheetMark));
        let first = at(world, 1);
        world.add_component(first, SheetMark).expect("it had none");
        world.remove_component::<Light>(first).expect("it was lit");
        let third = at(world, 3);
        assert!(world.despawn(third));
    });
    let sheet = Sheet::between(&below, &now);

    assert_eq!(sheet.traits, []);
    assert_eq!(sheet.drawn.entities, [id(9)]);
    let drawn = components(&sheet.drawn, id(9));
    assert!(drawn.keys().eq(["SheetMark", "Transform"].iter()));
    assert_eq!(sheet.added.entities, [id(1)]);
    assert!(components(&sheet.added, id(1))
        .keys()
        .eq(["SheetMark"].iter()));
    assert_eq!(sheet.removed.len(), 1);
    assert_eq!(sheet.removed[0].entity, id(1));
    assert_eq!(sheet.removed[0].components, ["Light"]);
    assert_eq!(sheet.erased, [id(3)]);
    assert!(!sheet.is_empty());

    let (merged, report) = sheet.over(&below);
    assert_eq!(children(&merged)[&None], children(&now)[&None]);
    assert_same_world(&merged, &now);
    assert_eq!(report, []);
}

#[test]
fn what_the_level_removed_stays_removed() {
    let below = three_roots();
    let moved = edited(&below, |world| {
        let second = at(world, 2);
        let pose = Transform::new(
            Vec3::ONE,
            khora_core::math::Quaternion::from_axis_angle(Vec3::Y, 1.0),
            Vec3::new(2.0, 2.0, 2.0),
        );
        assert!(world.set_component(second, pose));
        assert!(world.set_component(second, Name::new("moved")));
    });

    // Three values of two components on it: one report, for the entity.
    let today = without(&below, 2);
    let (merged, report) = laid(&below, &moved, &today);
    assert_same_world(&merged, &today);
    assert_eq!(report, [entry(2, "", "", ReportKind::RemovedFromScene)]);

    // Three values of one component: one report, for the component.
    let today = stripped::<Transform>(&below, 2);
    let (merged, report) = laid(&below, &moved, &today);
    assert_eq!(value::<Transform>(&merged, 2), None);
    assert_eq!(value::<Name>(&merged, 2), Some(Name::new("moved")));
    assert_eq!(
        report,
        [entry(2, "Transform", "", ReportKind::RemovedFromScene)]
    );

    // Two values under a variant that is gone: one report for each.
    let dimmed = with::<Light>(&below, 2, |light| match &mut light.light_type {
        khora_core::renderer::light::LightType::Point(point) => {
            point.range = 3.0;
            point.intensity = 4.0;
        }
        other => panic!("a point light, not {other:?}"),
    });
    let today = with::<Light>(&below, 2, |light| *light = Light::directional());
    let (merged, mut report) = laid(&below, &dimmed, &today);
    assert_same_world(&merged, &today);
    report.sort_by(|a, b| a.path.cmp(&b.path));
    let gone = |path| entry(2, "Light", path, ReportKind::RemovedFromScene);
    assert_eq!(
        report,
        [
            gone("light_type.Point.intensity"),
            gone("light_type.Point.range")
        ]
    );
}

/// An entity the level removed does not come back alone with what the player gave it.
#[test]
fn an_entity_the_level_removed_does_not_come_back_with_a_gift() {
    let below = three_roots();
    let today = without(&below, 2);
    let (merged, report) = laid(&below, &given(&below, 2, SheetMark), &today);
    assert_same_world(&merged, &today);
    assert_eq!(report, [entry(2, "", "", ReportKind::RemovedFromScene)]);
}

/// Taken off or erased by the player and gone from the level too: both agree.
#[test]
fn what_both_sides_removed_is_no_conflict() {
    let below = three_roots();
    for gone in [without(&below, 2), stripped::<Light>(&below, 2)] {
        let (merged, report) = laid(&below, &gone, &gone);
        assert_same_world(&merged, &gone);
        assert_eq!(report, []);
    }
}

/// The player's removal wins over the level's change, without a word.
#[test]
fn what_the_player_removed_stays_removed() {
    let below = three_roots();
    let today = with::<Light>(&below, 2, |light| light.enabled = false);
    let (merged, report) = laid(&below, &stripped::<Light>(&below, 2), &today);
    assert!(value::<Light>(&merged, 2).is_none());
    assert_eq!(report, []);

    let gone = without(&below, 2);
    let (merged, report) = laid(&below, &gone, &today);
    assert_same_world(&merged, &gone);
    assert_eq!(report, []);
}

#[test]
fn a_component_both_sides_added_is_the_sheets() {
    let below = three_roots();
    let purse = |coins| SheetPurse {
        coins,
        ..SheetPurse::default()
    };
    let now = given(&below, 1, purse(30));
    let today = given(&below, 1, purse(50));

    let (merged, report) = laid(&below, &now, &today);
    assert_eq!(value::<SheetPurse>(&merged, 1), Some(purse(30)));
    assert_eq!(
        report,
        [entry(1, "SheetPurse", "", ReportKind::BothChanged)]
    );

    let (merged, report) = laid(&below, &now, &now);
    assert_same_world(&merged, &now);
    assert_eq!(report, [], "the same component from both sides");
}

#[test]
fn what_hangs_from_an_erased_entity_goes_with_it() {
    let below = hung(&hung(&three_roots(), 2, Some(1)), 3, Some(2));
    let today = edited(&below, |world| {
        // Under the erased root, and under what hangs from it.
        let child = place(world, 10, Transform::identity());
        let (first, third) = (at(world, 1), at(world, 3));
        assert!(world.set_parent(child, Some(first)));
        let deep = place(world, 11, Transform::identity());
        assert!(world.set_parent(deep, Some(third)));
        let deeper = place(world, 12, Transform::identity());
        assert!(world.set_parent(deeper, Some(deep)));
        place(world, 13, Transform::identity());
    });
    let (merged, report) = laid(&below, &without(&below, 1), &today);
    assert_eq!(merged.entities, [id(13)]);
    assert_eq!(
        components(&merged, id(10)).len(),
        0,
        "no row is left behind"
    );
    assert_eq!(report, []);

    // What the player took out from under it first is not hanging from it.
    let saved = without(&hung(&below, 2, None), 1);
    let (merged, report) = laid(&below, &saved, &today);
    let mut left = merged.entities.clone();
    left.sort();
    assert_eq!(left, [2, 3, 11, 12, 13].map(id));
    assert_eq!(parent(&merged, id(2)), None);
    assert_eq!(parent(&merged, id(11)), Some(id(3)));
    assert_eq!(report, []);
}

/// Each side is sound alone; together the two would hang from each other.
#[test]
fn two_moves_never_make_a_loop() {
    let below = three_roots();
    let now = hung(&below, 1, Some(2));
    let today = hung(&below, 2, Some(1));
    let (merged, report) = laid(&below, &now, &today);
    assert_same_world(&merged, &today);
    assert_eq!(report, [entry(1, "Parent", "", ReportKind::MergeRefused)]);

    // A loop of three, one side of it the player's.
    let today = hung(&hung(&below, 2, Some(3)), 3, Some(1));
    let (merged, report) = laid(&below, &now, &today);
    assert_same_world(&merged, &today);
    assert_eq!(report, [entry(1, "Parent", "", ReportKind::MergeRefused)]);
}

/// Moving an entity is a change of its `Parent`, merged as any other.
#[test]
fn a_move_and_a_change_are_both_kept() {
    let below = three_roots();
    let now = hung(&below, 2, Some(1));
    let today = with::<Name>(&below, 2, |name| *name = Name::new("renamed"));
    let (merged, report) = laid(&below, &now, &today);
    assert_eq!(parent(&merged, id(2)), Some(id(1)));
    assert_eq!(value::<Name>(&merged, 2), Some(Name::new("renamed")));
    assert_eq!(
        merged.entities,
        [1, 3, 2].map(id),
        "roots, then breadth first"
    );
    assert_eq!(report, []);
}

/// An unchanged world leaves every part of the sheet empty.
#[test]
fn a_sheet_with_one_part_filled_is_not_empty() {
    let placed = ChildOrder {
        parent: None,
        placed: Vec::new(),
    };
    assert!(Sheet::default().is_empty());
    let sheets = [
        Sheet {
            traits: vec![TraitColumn::default()],
            ..Sheet::default()
        },
        Sheet {
            drawn: three_roots(),
            ..Sheet::default()
        },
        Sheet {
            added: three_roots(),
            ..Sheet::default()
        },
        Sheet {
            removed: vec![crate::scene::RemovedComponents {
                entity: id(1),
                components: vec!["Light".to_owned()],
            }],
            ..Sheet::default()
        },
        Sheet {
            erased: vec![id(1)],
            ..Sheet::default()
        },
        Sheet {
            orders: vec![placed],
            ..Sheet::default()
        },
    ];
    for sheet in sheets {
        assert!(!sheet.is_empty(), "{sheet:?}");
    }
}
