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

//! What a merge keeps when both sides moved a value: the rules, the types that
//! carry their own, the checks and the tolerances.

use khora_core::math::{Quaternion, Vec3};
use khora_core::merge::{Best, Counter, Gauge};

use super::fixtures::{SheetCreature, SheetForm, SheetHealth, SheetPurse, SheetVitals};
use super::*;
use crate::ecs::{Camera, ProjectionType, Transform};

/// A level holding `purse` on its entity 1.
fn purse_level(purse: SheetPurse) -> SceneRecord {
    level(|world| {
        place(world, 1, purse);
    })
}

/// The purse of entity 1.
fn purse(record: &SceneRecord) -> SheetPurse {
    value(record, 1).expect("it holds one")
}

/// A gauge at `current` of `max`.
fn gauge(current: f32, max: f32) -> Gauge {
    Gauge { current, max }
}

/// A purse holding 100 of everything.
fn hundreds() -> SheetPurse {
    SheetPurse {
        coins: 100,
        arrows: 100,
        seconds: 100,
        weight: 100.0,
        wave: 100,
        height: 100.0,
        title: "100".to_owned(),
        level: 100,
    }
}

/// From 100, the player at 130 and the level at 150: the player's 130, the
/// level's 150 and the 30 gained, the best of the two.
#[test]
fn keep_relative_highest() {
    let below = purse_level(hundreds());
    let now = with::<SheetPurse>(&below, 1, |purse| {
        purse.level = 130;
        purse.coins = 130;
        purse.weight = 130.0;
        purse.wave = 130;
        purse.height = 160.0;
    });
    let today = with::<SheetPurse>(&below, 1, |purse| {
        purse.level = 150;
        purse.coins = 150;
        purse.weight = 150.0;
        purse.wave = 150;
        purse.height = 150.0;
    });
    let sheet = Sheet::between(&below, &now);

    let (merged, report) = sheet.over(&today);
    let merged = purse(&merged);
    assert_eq!(merged.level, 130, "kept");
    assert_eq!((merged.coins, merged.weight), (180, 180.0), "relative");
    assert_eq!((merged.wave, merged.height), (150, 160.0), "highest");
    assert_eq!(
        report,
        [entry(1, "SheetPurse", "level", ReportKind::BothChanged)]
    );

    let (untouched, report) = sheet.over(&below);
    assert_same_world(&untouched, &now);
    assert_eq!(report, []);
}

/// Adding the difference back would round, taking the greater would raise:
/// over the level it was taken from, a sheet gives each value as it was.
#[test]
fn a_level_that_did_not_move_gives_the_value_back_exactly() {
    let creature = SheetCreature {
        vitals: SheetVitals {
            health: gauge(0.3, 0.7),
        },
        longest: Best(9.0),
        kills: Counter(5),
        ..SheetCreature::default()
    };
    let below = level(|world| {
        let purse = SheetPurse {
            weight: 1.0e8,
            height: 9.0,
            ..hundreds()
        };
        place(world, 1, (purse, creature));
    });
    let now = edited(&below, |world| {
        let entity = at(world, 1);
        let purse = SheetPurse {
            coins: i64::MIN,
            arrows: 0,
            seconds: u64::MAX,
            weight: 0.1,
            wave: 3,
            height: -0.0,
            title: String::new(),
            level: i32::MIN,
        };
        let creature = SheetCreature {
            // Past its maximum: an author's value, not the merge's to correct.
            vitals: SheetVitals {
                health: gauge(0.9, 0.7),
            },
            longest: Best(1.0),
            kills: Counter(i64::MIN),
            ..creature
        };
        assert!(world.set_component(entity, purse));
        assert!(world.set_component(entity, creature));
    });
    let (merged, report) = laid(&below, &now, &below);
    assert_same_world(&merged, &now);
    assert_eq!(report, []);
}

/// The coins, arrows, seconds and weight a sheet from `was` to `now` gives over `today`.
fn relative(was: SheetPurse, now: SheetPurse, today: SheetPurse) -> (SheetPurse, Vec<ReportEntry>) {
    let [was, now, today] = [was, now, today].map(purse_level);
    let (merged, report) = laid(&was, &now, &today);
    (purse(&merged), report)
}

#[test]
fn a_relative_value_never_leaves_its_type() {
    let of = |coins, arrows, seconds| SheetPurse {
        coins,
        arrows,
        seconds,
        ..SheetPurse::default()
    };
    let (merged, report) = relative(of(0, 100, 0), of(i64::MAX, 250, u64::MAX), of(10, 200, 5));
    let high = (merged.coins, merged.arrows, merged.seconds);
    assert_eq!(high, (i64::MAX, 255, u64::MAX));
    assert_eq!(report, []);

    let (merged, report) = relative(of(0, 100, 10), of(i64::MIN, 0, 0), of(-10, 50, 5));
    let low = (merged.coins, merged.arrows, merged.seconds);
    assert_eq!(low, (i64::MIN, 0, 0));
    assert_eq!(report, []);

    // The difference alone is past an `i64`; the result is not.
    let (merged, _) = relative(of(i64::MIN, 0, 0), of(i64::MAX, 0, 0), of(i64::MIN, 0, 0));
    assert_eq!(merged.coins, i64::MAX);
    let (merged, _) = relative(of(i64::MIN, 0, 0), of(i64::MAX, 0, 0), of(-i64::MAX, 0, 0));
    assert_eq!(merged.coins, i64::MAX);
    // Exact past what an `f64` tells apart.
    let far = 1 << 60;
    let (merged, _) = relative(of(far, 0, 0), of(far + 1, 0, 0), of(far + 2, 0, 0));
    assert_eq!(merged.coins, far + 3);
}

/// A sum past the greatest float is no value: the player's is kept, and said.
#[test]
fn a_relative_float_that_overflows_is_kept() {
    let of = |weight| SheetPurse {
        weight,
        ..SheetPurse::default()
    };
    let (merged, report) = relative(of(0.0), of(3.0e38), of(2.0e38));
    assert_eq!(merged.weight, 3.0e38);
    assert_eq!(
        report,
        [entry(1, "SheetPurse", "weight", ReportKind::BothChanged)]
    );
}

/// Read back without the level's former value, a relative column keeps the player's.
#[test]
fn a_relative_column_without_its_former_values_is_kept() {
    let below = purse_level(hundreds());
    let now = with::<SheetPurse>(&below, 1, |purse| purse.coins = 130);
    let today = with::<SheetPurse>(&below, 1, |purse| purse.coins = 150);
    let mut sheet = Sheet::between(&below, &now);
    assert_eq!(sheet.traits.len(), 1);
    assert_eq!(sheet.traits[0].was, [Record::I64(100)]);
    sheet.traits[0].was.clear();

    let (merged, report) = sheet.over(&today);
    assert_eq!(purse(&merged).coins, 130);
    assert_eq!(
        report,
        [entry(1, "SheetPurse", "coins", ReportKind::BothChanged)]
    );
}

#[test]
fn both_sides_moving_is_reported_once_per_leaf() {
    let below = level(|world| {
        place(world, 1, (hundreds(), Transform::identity()));
    });
    let moved = |level: i32, title: &str, at: Vec3| {
        edited(&below, |world| {
            let entity = self::at(world, 1);
            let purse = SheetPurse {
                level,
                title: title.to_owned(),
                ..hundreds()
            };
            assert!(world.set_component(entity, purse));
            assert!(world.set_component(entity, Transform::from_translation(at)));
        })
    };
    let now = moved(130, "player", Vec3::new(1.0, 2.0, 3.0));
    let today = moved(150, "level", Vec3::new(4.0, 5.0, 6.0));

    let (merged, mut report) = laid(&below, &now, &today);
    assert_same_world(&merged, &now);
    report.sort_by(|a, b| (&a.component, &a.path).cmp(&(&b.component, &b.path)));
    assert_eq!(
        report,
        [
            entry(1, "SheetPurse", "level", ReportKind::BothChanged),
            entry(1, "SheetPurse", "title", ReportKind::BothChanged),
            entry(1, "Transform", "translation", ReportKind::BothChanged),
        ]
    );

    for (now, today) in [(&now, &below), (&below, &today), (&now, &now)] {
        let (_, report) = laid(&below, now, today);
        assert_eq!(report, [], "only one side moved, or both to one value");
    }
}

/// The camera a test starts from: planes at 0.1 and 1000.
fn camera_level() -> SceneRecord {
    level(|world| {
        place(world, 1, Camera::default_perspective());
    })
}

/// A near plane from one side past the far plane of the other makes no image:
/// the player's camera comes back whole, not a mix nobody made.
#[test]
fn a_merge_that_breaks_a_check_is_refused_whole() {
    let below = camera_level();
    let now = with::<Camera>(&below, 1, |camera| {
        camera.z_near = 50.0;
        camera.projection = ProjectionType::Perspective { fov_y_radians: 0.5 };
    });
    let today = with::<Camera>(&below, 1, |camera| {
        camera.z_far = 10.0;
        camera.is_active = false;
        camera.projection = ProjectionType::Perspective { fov_y_radians: 2.0 };
    });
    let sheet = Sheet::between(&below, &now);
    let whole = components(&sheet.witnesses, id(1));
    assert!(same(whole["Camera"], components(&now, id(1))["Camera"]));

    let (merged, report) = sheet.over(&today);
    assert_same_world(&merged, &now);
    assert_eq!(report, [entry(1, "Camera", "", ReportKind::MergeRefused)]);
}

/// Refusing is for what the merge itself breaks: a checked component takes
/// both sides, and a level already unusable is not the merge's doing.
#[test]
fn a_witness_never_holds_back_a_patch() {
    let below = camera_level();
    let now = with::<Camera>(&below, 1, |camera| camera.z_near = 0.5);
    let patched = with::<Camera>(&below, 1, |camera| camera.z_far = 400.0);
    let broken = with::<Camera>(&below, 1, |camera| camera.z_far = -400.0);
    for today in [patched, broken] {
        let (merged, report) = laid(&below, &now, &today);
        let far = value::<Camera>(&today, 1).expect("it holds one").z_far;
        let camera = value::<Camera>(&merged, 1).expect("it holds one");
        assert_eq!((camera.z_near, camera.z_far), (0.5, far));
        assert_eq!(report, []);
    }
}

/// A body settling moves by less than anyone sees. Measured from the level,
/// not from the last look: a slow drift is written once past the tolerance.
#[test]
fn a_nudge_under_the_tolerance_writes_nothing() {
    let turn = Quaternion::from_axis_angle(Vec3::Y, 1.0);
    let below = level(|world| {
        let pose = Transform::new(Vec3::ZERO, turn, Vec3::ONE);
        place(world, 1, pose);
    });
    let nudged = |edit: fn(&mut Transform)| {
        let now = with::<Transform>(&below, 1, edit);
        Sheet::between(&below, &now)
    };
    assert!(nudged(|pose| pose.translation = Vec3::new(5e-5, -5e-5, 5e-5)).is_empty());
    assert!(nudged(|pose| pose.scale.x += 5e-5).is_empty());
    assert!(nudged(|pose| pose.rotation = -pose.rotation).is_empty());
    assert!(nudged(|pose| {
        pose.rotation = -(Quaternion::from_axis_angle(Vec3::X, 5e-5) * pose.rotation);
    })
    .is_empty());

    let turned = nudged(|pose| {
        pose.rotation = Quaternion::from_axis_angle(Vec3::X, 5e-4) * pose.rotation;
    });
    assert_eq!(only_trait(&turned).path.to_string(), "rotation");
    let lost = nudged(|pose| pose.translation.y = f32::NAN);
    assert_eq!(only_trait(&lost).path.to_string(), "translation");

    let mut drifting = below.clone();
    for step in 1..=3 {
        drifting = with::<Transform>(&drifting, 1, |pose| pose.translation.x += 4e-5);
        let sheet = Sheet::between(&below, &drifting);
        assert_eq!(sheet.is_empty(), step < 3, "after {step} nudges");
        assert_eq!(sheet.traits.is_empty(), step < 3, "after {step} nudges");
    }
    assert_same_world(&laid(&below, &drifting, &below).0, &drifting);
}

/// What a sheet makes of the health gauge of a creature, a beast's rage and a
/// component that is a gauge, all moved from `was` to `now` over `today`.
#[track_caller]
fn merged_gauge(was: Gauge, now: Gauge, today: Gauge) -> (Gauge, bool) {
    let holding = |gauge| {
        level(|world| {
            let creature = SheetCreature {
                vitals: SheetVitals { health: gauge },
                form: SheetForm::Beast {
                    rage: gauge,
                    claws: 1,
                },
                ..SheetCreature::default()
            };
            place(world, 1, (creature, SheetHealth(gauge)));
        })
    };
    let (merged, report) = laid(&holding(was), &holding(now), &holding(today));
    let creature = value::<SheetCreature>(&merged, 1).expect("it holds one");
    let SheetForm::Beast { rage, claws: 1 } = creature.form else {
        panic!("still a beast: {creature:?}");
    };
    let health = value::<SheetHealth>(&merged, 1).expect("it holds one").0;
    assert_eq!(rage, creature.vitals.health, "nested in an enum");
    assert_eq!(health, creature.vitals.health, "the component itself");
    if !report.is_empty() {
        for expected in [
            entry(1, "SheetHealth", "", ReportKind::BothChanged),
            entry(1, "SheetCreature", "vitals.health", ReportKind::BothChanged),
            entry(
                1,
                "SheetCreature",
                "form.Beast.rage",
                ReportKind::BothChanged,
            ),
        ] {
            assert!(report.contains(&expected), "{report:?}");
        }
        assert_eq!(report.len(), 3, "{report:?}");
    }
    (health, !report.is_empty())
}

/// 130 of damage stay 130 when the author gives more health.
#[test]
fn a_gauge_keeps_its_wound() {
    let full = gauge(250.0, 250.0);
    let wounded = gauge(120.0, 250.0);
    assert_eq!(
        merged_gauge(full, wounded, gauge(300.0, 300.0)),
        (gauge(170.0, 300.0), false)
    );
    // A maximum lowered under the wound leaves nothing, not less.
    assert_eq!(
        merged_gauge(full, wounded, gauge(100.0, 100.0)),
        (gauge(0.0, 100.0), false)
    );
    // Only the player moved the maximum, so it is the player's.
    assert_eq!(
        merged_gauge(full, gauge(400.0, 400.0), gauge(200.0, 250.0)),
        (gauge(400.0, 400.0), false)
    );
    // Both moved it: the player's, and said.
    assert_eq!(
        merged_gauge(full, gauge(380.0, 400.0), gauge(300.0, 300.0)),
        (gauge(380.0, 400.0), true)
    );
}

/// What a sheet makes of a creature's kills and longest run, the rest untouched.
fn merged_score(
    was: (i64, f64),
    now: (i64, f64),
    today: (i64, f64),
) -> (i64, f64, Vec<ReportEntry>) {
    let [was, now, today] = [was, now, today].map(|(kills, longest)| {
        level(|world| {
            let creature = SheetCreature {
                kills: Counter(kills),
                longest: Best(longest),
                ..SheetCreature::default()
            };
            place(world, 1, creature);
        })
    });
    let (merged, report) = laid(&was, &now, &today);
    let merged = value::<SheetCreature>(&merged, 1).expect("it holds one");
    (merged.kills.0, merged.longest.0, report)
}

#[test]
fn a_counter_adds_up() {
    let kills = |was, now, today| merged_score((was, 0.0), (now, 0.0), (today, 0.0)).0;
    assert_eq!(kills(10, 7, 20), 17);
    assert_eq!(kills(10, 25, 20), 35);
    assert_eq!(kills(0, i64::MAX, 10), i64::MAX);
    assert_eq!(kills(0, i64::MIN, -10), i64::MIN);
    assert_eq!(merged_score((10, 0.0), (7, 0.0), (20, 0.0)).2, []);
}

#[test]
fn a_best_stays_the_best() {
    let longest = |was, now, today| merged_score((0, was), (0, now), (0, today)).1;
    assert_eq!(longest(10.0, 30.0, 20.0), 30.0);
    assert_eq!(longest(10.0, 30.0, 40.0), 40.0);
    assert_eq!(longest(10.0, -5.0, 20.0), 20.0);
    assert_eq!(merged_score((0, 10.0), (0, 30.0), (0, 40.0)).2, []);
}
