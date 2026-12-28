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

//! An override is a value merged as one: a position whole, whichever of its
//! axes changed, and a number inside an enum's variant by itself.

use khora_sdk::khora_core::renderer::light::{LightType, PointLight};

use super::reverts::revert_all;
use super::*;

/// Where the turret's barrel stands in its stamp.
const RAISED: Vec3 = Vec3::new(0.0, 1.0, 0.0);

/// The point light the root of `placed` carries.
fn point_light(placed: &mut Placed) -> &mut PointLight {
    let light = placed
        .world
        .get_component_mut::<Light>(placed.root)
        .expect("the root is lit")
        .into_inner();
    match &mut light.light_type {
        LightType::Point(point) => point,
        other => panic!("the turret holds a point light, not {other:?}"),
    }
}

/// Sets `type_name` of `entity` to its live value with `path` reverted, as the
/// inspector's arrow does.
fn revert_field(placed: &mut Placed, entity: EntityId, type_name: &str, path: &[String]) {
    let inspected = placed.inspect(entity);
    let live = component_json(&placed.world, entity, type_name).expect("the entity holds it");
    let stamp = stamp_value(&inspected, type_name).expect("the stamp gives it");
    let value = reverted(&live, stamp, path);
    apply(
        &mut placed.world,
        vec![PropertyEdit::SetComponentJson {
            entity,
            type_name: type_name.to_owned(),
            value,
        }],
    );
}

/// One axis moved overrides the position, one mark for the three axes. Reverted,
/// the position is the stamp's whole and a scale overridden beside it stays;
/// the whole imprint reverted, neither is left and the root stands where it was.
#[test]
fn a_changed_axis_marks_the_whole_position() {
    let mut placed = placed();
    let barrel = placed.barrel;

    for moved in [Vec3::new(5.0, 1.0, 0.0), Vec3::new(5.0, 1.0, -2.0)] {
        *placed.translation_mut(barrel) = moved;
        let inspected = placed.inspect(barrel);
        assert_eq!(
            inspected.fields_of("Transform"),
            &[path(&["translation"])][..],
            "moved to {moved:?}"
        );
        assert_eq!(inspected.override_count(), 1, "moved to {moved:?}");
    }

    let scaled = Vec3::new(1.0, 2.0, 1.0);
    placed
        .world
        .get_component_mut::<Transform>(barrel)
        .expect("placed")
        .scale = scaled;
    revert_field(&mut placed, barrel, "Transform", &path(&["translation"]));
    let transform = *placed
        .world
        .get_component::<Transform>(barrel)
        .expect("placed");
    assert_eq!(transform.translation, RAISED, "the stamp's position");
    assert_eq!(transform.scale, scaled, "the scale is another value");
    assert_eq!(
        placed.inspect(barrel).fields_of("Transform"),
        &[path(&["scale"])][..]
    );

    let placement = Vec3::new(10.0, 0.0, -4.0);
    *placed.translation_mut(placed.root) = placement;
    placed.translation_mut(barrel).x = 5.0;
    revert_all(&mut placed);
    let transform = *placed
        .world
        .get_component::<Transform>(barrel)
        .expect("placed");
    assert_eq!(
        (transform.translation, transform.scale),
        (RAISED, Vec3::ONE)
    );
    assert_eq!(*placed.translation_mut(placed.root), placement);
    assert_eq!(placed.inspect(barrel).override_count(), 0);
}

/// A light's range is a value of its own inside its variant: marked and reverted
/// alone, while its colour, one channel changed, is marked whole.
#[test]
fn a_lights_range_is_marked_alone() {
    let mut placed = placed();
    let root = placed.root;
    let stamps = point_light(&mut placed).range;
    point_light(&mut placed).range = stamps + 15.0;
    let range = path(&["light_type", "Point", "range"]);
    let color = path(&["light_type", "Point", "color"]);

    let inspected = placed.inspect(root);
    assert_eq!(
        inspected.fields_of("Light"),
        std::slice::from_ref(&range),
        "the range alone"
    );

    let changed = point_light(&mut placed).color.r * 0.5;
    point_light(&mut placed).color.r = changed;
    let marked = placed.inspect(root).fields_of("Light").to_vec();
    assert_eq!(sorted(marked), [color.clone(), range.clone()]);

    revert_field(&mut placed, root, "Light", &range);
    assert_eq!(point_light(&mut placed).range, stamps);
    assert_eq!(
        point_light(&mut placed).color.r,
        changed,
        "still overridden"
    );
    assert_eq!(placed.inspect(root).fields_of("Light"), &[color][..]);
}

/// What a variant carries is one value when it is a vector: a box collider's
/// edge changed marks the whole shape, and reverting it brings the stamp's box back.
#[test]
fn an_edge_of_a_box_marks_the_whole_shape() {
    use khora_sdk::khora_core::physics::ColliderShape;
    use khora_sdk::khora_data::ecs::Collider;

    let half = Vec3::new(0.5, 1.0, 1.5);
    let mut made = World::new();
    let wall = made.spawn((Transform::identity(), Collider::new_box(half)));
    made.mark_authored(wall).expect("authored");
    let stamp = AssetUUID::new();
    let record = capture_subtree(&made, wall).expect("the wall captures");
    let library = Library(HashMap::from([(stamp, record)]));
    let mut world = GameWorld::new();
    let root = lay_stamp(world.inner_world_mut(), stamp, &library).expect("the wall instantiates");
    world
        .get_component_mut::<Collider>(root)
        .expect("solid")
        .shape = ColliderShape::Box(Vec3::new(4.0, half.y, half.z));

    let inspected = inspect_stamp(&world, root, &library).expect("an imprint");
    let shape = path(&["shape"]);
    assert_eq!(
        inspected.fields_of("Collider"),
        std::slice::from_ref(&shape)
    );

    let live = component_json(&world, root, "Collider").expect("solid");
    let theirs = stamp_value(&inspected, "Collider").expect("the stamp's collider");
    let value = reverted(&live, theirs, &shape);
    apply(
        &mut world,
        vec![PropertyEdit::SetComponentJson {
            entity: root,
            type_name: "Collider".to_owned(),
            value,
        }],
    );
    let shape = &world
        .get_component::<Collider>(root)
        .expect("still solid")
        .shape;
    assert!(
        matches!(shape, ColliderShape::Box(edges) if *edges == half),
        "{shape:?}"
    );
}
