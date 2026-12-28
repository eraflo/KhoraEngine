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

//! What a sheet compares by itself, and what it looks into.

use khora_core::math::{
    AffineTransform, LinearRgba, Mat4, Quaternion, Ray, Vec2, Vec3, Vec4, FRAC_PI_2,
};
use khora_core::merge::{Best, Counter, Gauge};
use khora_core::renderer::light::LightType;

use super::fixtures::{
    SheetCreature, SheetEveryKind, SheetEveryLeaf, SheetForm, SheetHealth, SheetPack,
};
use super::*;
use crate::ecs::{Light, Transform};
use crate::scene::sheet::{steps_to_leaf, Digest, LeafPath, LeafStep};
use crate::scene::ComponentRegistration;

/// A saved type of the engine's math or merge module is one value: a column of
/// its field, holding it whole.
#[test]
fn every_math_type_that_is_saved_is_a_leaf() {
    type Edit = fn(&mut SheetEveryLeaf);
    let edits: [(&str, Edit); 11] = [
        ("affine", |all| {
            all.affine = AffineTransform::from_translation(Vec3::X)
        }),
        ("colour", |all| all.colour = LinearRgba::RED),
        ("matrix", |all| all.matrix = Mat4::from_translation(Vec3::Y)),
        ("turn", |all| {
            all.turn = Quaternion::from_axis_angle(Vec3::Y, 1.0)
        }),
        ("ray", |all| all.ray = Ray::new(Vec3::ONE, Vec3::X)),
        ("flat", |all| all.flat = Vec2::new(0.0, 1.0)),
        ("point", |all| all.point = Vec3::new(0.0, 0.0, 1.0)),
        ("four", |all| all.four = Vec4::W),
        ("gauge", |all| {
            all.gauge = Gauge {
                current: 0.0,
                max: 5.0,
            }
        }),
        ("counter", |all| all.counter = Counter(4)),
        ("best", |all| all.best = Best(4.0)),
    ];
    let below = level(|world| {
        place(world, 1, SheetEveryLeaf::default());
    });
    for (field, edit) in edits {
        let now = with(&below, 1, edit);
        let sheet = Sheet::between(&below, &now);

        let column = only_trait(&sheet);
        assert_eq!(column.component, "SheetEveryLeaf");
        assert_eq!(
            column.path,
            LeafPath(vec![LeafStep::Field(field.to_owned())])
        );
        assert_eq!(column.path.to_string(), field);
        assert_eq!(column.rows, [id(1)]);
        let held = |record| inside(components(record, id(1))["SheetEveryLeaf"], field).clone();
        assert_eq!(bare(&column.values[0]), bare(&held(&now)), "{field}");
        // A leaf that is a newtype may be held with or without its wrapper.
        let was = held(&below);
        let digests = [Digest::of(&was), Digest::of(bare(&was))];
        assert!(digests.contains(&column.below[0]), "{field}");
    }
}

/// Two quarter turns on two axes: mixed axis by axis they would be no rotation.
#[test]
fn a_rotation_is_never_merged_axis_by_axis() {
    let below = level(|world| {
        place(world, 1, Transform::identity());
    });
    let turned = |axis| {
        with::<Transform>(&below, 1, |pose| {
            pose.rotation = Quaternion::from_axis_angle(axis, FRAC_PI_2);
        })
    };
    let (merged, report) = laid(&below, &turned(Vec3::X), &turned(Vec3::Y));

    let rotation = value::<Transform>(&merged, 1).expect("placed").rotation;
    assert_eq!(rotation, Quaternion::from_axis_angle(Vec3::X, FRAC_PI_2));
    assert!((rotation.magnitude() - 1.0).abs() < 1e-6);
    assert_eq!(
        report,
        [entry(1, "Transform", "rotation", ReportKind::BothChanged)]
    );
}

/// The point light a test changes.
fn point_light(light: &mut Light) -> &mut khora_core::renderer::light::PointLight {
    match &mut light.light_type {
        LightType::Point(point) => point,
        other => panic!("a point light, not {other:?}"),
    }
}

#[test]
fn the_same_variant_is_compared_field_by_field() {
    let below = level(|world| {
        place(world, 1, Light::point());
    });
    let now = with::<Light>(&below, 1, |light| point_light(light).range = 77.0);
    let today = with::<Light>(&below, 1, |light| {
        point_light(light).color = LinearRgba::RED;
    });

    let sheet = Sheet::between(&below, &now);
    let column = only_trait(&sheet);
    let steps = [
        LeafStep::Field("light_type".to_owned()),
        LeafStep::Variant("Point".to_owned()),
        LeafStep::Field("range".to_owned()),
    ];
    assert_eq!(column.path, LeafPath(steps.to_vec()));
    assert_eq!(column.path.to_string(), "light_type.Point.range");

    let (merged, report) = sheet.over(&today);
    let mut light = value::<Light>(&merged, 1).expect("lit");
    assert_eq!(point_light(&mut light).range, 77.0);
    assert_eq!(point_light(&mut light).color, LinearRgba::RED);
    assert_eq!(report, []);
}

/// One variant for another is one value; under a variant the level lacks,
/// there is nothing to move.
#[test]
fn another_variant_is_replaced_whole() {
    let below = level(|world| {
        place(world, 1, Light::point());
    });
    let ranged = with::<Light>(&below, 1, |light| point_light(light).range = 77.0);
    let spot = with::<Light>(&below, 1, |light| *light = Light::spot());

    let sheet = Sheet::between(&below, &spot);
    assert_eq!(only_trait(&sheet).path.to_string(), "light_type");
    let (merged, report) = sheet.over(&ranged);
    assert_same_world(&merged, &spot);
    assert_eq!(
        report,
        [entry(1, "Light", "light_type", ReportKind::BothChanged)]
    );

    let (merged, report) = laid(&below, &ranged, &spot);
    assert_same_world(&merged, &spot);
    assert_eq!(
        report,
        [entry(
            1,
            "Light",
            "light_type.Point.range",
            ReportKind::RemovedFromScene
        )]
    );
}

/// A newtype adds no step: the path of a component that is one is empty.
#[test]
fn a_newtype_is_looked_through() {
    let below = level(|world| {
        let health = SheetHealth(Gauge {
            current: 10.0,
            max: 10.0,
        });
        place(world, 1, (health, SheetPack::default()));
    });
    let now = with::<SheetHealth>(&below, 1, |health| health.0.current = 4.0);
    let sheet = Sheet::between(&below, &now);
    let column = only_trait(&sheet);
    assert_eq!(column.component, "SheetHealth");
    assert_eq!(column.path, LeafPath::default());
    assert_eq!(column.path.to_string(), "");
    assert_same_world(&sheet.over(&below).0, &now);

    let now = with::<SheetPack>(&below, 1, |pack| pack.wrapped.0.armour = 2.0);
    let sheet = Sheet::between(&below, &now);
    assert_eq!(only_trait(&sheet).path.to_string(), "wrapped.armour");
    assert_same_world(&sheet.over(&below).0, &now);
}

#[test]
fn a_whole_field_is_never_looked_into() {
    let below = level(|world| {
        place(world, 1, SheetPack::default());
    });
    let now = with::<SheetPack>(&below, 1, |pack| {
        pack.open.armour = 3.0;
        pack.kept.armour = 3.0;
    });
    let today = with::<SheetPack>(&below, 1, |pack| {
        pack.open.speed = 8.0;
        pack.kept.speed = 8.0;
    });
    let (merged, report) = laid(&below, &now, &today);

    let pack = value::<SheetPack>(&merged, 1).expect("it holds one");
    assert_eq!((pack.open.armour, pack.open.speed), (3.0, 8.0));
    assert_eq!((pack.kept.armour, pack.kept.speed), (3.0, 0.0));
    assert_eq!(
        report,
        [entry(1, "SheetPack", "kept", ReportKind::BothChanged)]
    );
}

/// How many steps of `path` lead to a value merged as one, in a world's `component`.
#[track_caller]
fn steps<T: Component>(component: &str, value: T, path: &[&str]) -> usize {
    let record = level(|world| {
        place(world, 1, value);
    });
    let registration = inventory::iter::<ComponentRegistration>
        .into_iter()
        .find(|registration| registration.type_name == component)
        .unwrap_or_else(|| panic!("`{component}` is registered"));
    let held = components(&record, id(1))[component];
    let path: Vec<String> = path.iter().map(|step| (*step).to_owned()).collect();
    steps_to_leaf(registration, held, &path)
}

/// A place inside a value merged as one is that value's: a position's `x` is its position.
#[test]
fn a_place_inside_a_leaf_leads_to_the_leaf() {
    let pose = |path: &[&str]| steps("Transform", Transform::identity(), path);
    assert_eq!(pose(&["translation", "x"]), 1);
    assert_eq!(pose(&["rotation", "w"]), 1);

    let every = |path: &[&str]| steps("SheetEveryLeaf", SheetEveryLeaf::default(), path);
    assert_eq!(every(&["matrix", "cols", "0", "x"]), 1);
    assert_eq!(every(&["gauge", "current"]), 1);
    assert_eq!(every(&["counter"]), 1);

    let kind = |path: &[&str]| steps("SheetEveryKind", SheetEveryKind::default(), path);
    assert_eq!(kind(&["list", "1"]), 1);
    assert_eq!(kind(&["pair", "0"]), 1);
    assert_eq!(kind(&["table", "one"]), 1);
}

/// A struct is looked into, behind a newtype too; one its field keeps whole is not.
#[test]
fn a_place_in_a_struct_leads_to_its_field() {
    let pack = |path: &[&str]| steps("SheetPack", SheetPack::default(), path);
    assert_eq!(pack(&["open", "armour"]), 2);
    assert_eq!(pack(&["wrapped", "armour"]), 2);
    assert_eq!(pack(&["kept", "armour"]), 1);
}

/// A variant is a step of the path, as a field is.
#[test]
fn a_place_in_a_variant_leads_to_its_field() {
    let light = |path: &[&str]| steps("Light", Light::point(), path);
    assert_eq!(light(&["light_type", "Point", "range"]), 3);
    assert_eq!(light(&["light_type", "Point", "color", "r"]), 3);
    assert_eq!(light(&["enabled"]), 1);

    let beast = SheetCreature {
        form: SheetForm::Beast {
            rage: Gauge::default(),
            claws: 3,
        },
        ..SheetCreature::default()
    };
    let creature = |path: &[&str]| steps("SheetCreature", beast, path);
    assert_eq!(creature(&["form", "Beast", "rage", "current"]), 3);
    assert_eq!(creature(&["vitals", "health", "max"]), 2);
}

/// A path that stops short of a leaf is a place of its own, and a component
/// that is one value is reached without a step.
#[test]
fn a_place_above_the_leaves_is_kept() {
    assert_eq!(steps("Transform", Transform::identity(), &[]), 0);
    assert_eq!(steps("SheetPack", SheetPack::default(), &["open"]), 1);
    let light = |path: &[&str]| steps("Light", Light::point(), path);
    assert_eq!(light(&["light_type"]), 1);
    assert_eq!(light(&["light_type", "Point"]), 2);
    assert_eq!(
        steps("SheetHealth", SheetHealth::default(), &["current"]),
        0
    );
}
