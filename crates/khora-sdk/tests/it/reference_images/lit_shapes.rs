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

//! Lit shapes: spheres from rough to smooth and from plastic to metal, a
//! textured cube with a normal map, under a sun, a point and a spot light.

use super::rendering::draw;
use super::scene::{add_texture, spawn_camera, Scene, FORWARD_PLUS, LIT, UNLIT};
use super::{assert_is_drawn_as, assert_looks_as_its_reference};
use khora_sdk::khora_core::renderer::light::MAX_POINT_LIGHTS;
use khora_sdk::prelude::ecs::{Light, LightType};
use khora_sdk::prelude::materials::StandardMaterial;
use khora_sdk::prelude::math::{LinearRgba, Quaternion, Vec3};
use khora_sdk::{spawn_cube_at, spawn_plane, spawn_sphere, GameWorld, OffscreenAdapter, Vessel};

/// The scene, on the lane most games are drawn by.
const LIT_SHAPES: Scene = Scene {
    name: "lit_shapes",
    build,
    provide: |_| {},
    levels: LIT,
};

fn build(world: &mut GameWorld) {
    spawn_camera(world, Vec3::new(0.0, 2.2, 5.4), 0.28);
    spawn_lights(world);

    let ground = world.add_material(StandardMaterial {
        base_color: LinearRgba::new(0.4, 0.4, 0.4, 1.0),
        roughness: 0.9,
        ..Default::default()
    });
    spawn_plane(world, 20.0, 0.0).with_component(ground).build();

    // The front row is plastic, the back row metal; each goes from smooth to rough.
    for (row, metallic) in [(0.0_f32, 0.0_f32), (-1.6, 1.0)] {
        for (column, roughness) in [(-2.4_f32, 0.1_f32), (-0.9, 0.5), (0.6, 0.9)] {
            let material = world.add_material(StandardMaterial {
                base_color: LinearRgba::new(0.8, 0.25 + 0.3 * metallic, 0.15, 1.0),
                metallic,
                roughness,
                ..Default::default()
            });
            spawn_sphere(world, 0.6, 32, 16)
                .at_position(Vec3::new(column, 0.6 - row * 0.5, row))
                .with_component(material)
                .build();
        }
    }

    let checker = add_texture(world, 8, |x, y| match (x + y) % 2 {
        0 => [235, 235, 235, 255],
        _ => [40, 90, 160, 255],
    });
    // Ridges along Y: one side of each leans left, the other right.
    let ridges = add_texture(world, 8, |x, _| match x % 2 {
        0 => [80, 128, 246, 255],
        _ => [176, 128, 246, 255],
    });
    let textured = world.add_material(StandardMaterial {
        base_color_texture: Some(checker),
        normal_map: Some(ridges),
        roughness: 0.4,
        ..Default::default()
    });
    spawn_cube_at(world, Vec3::new(2.4, 0.7, 0.0), 1.2)
        .with_rotation(Quaternion::from_axis_angle(Vec3::Y, 0.6))
        .with_component(textured)
        .build();
}

fn spawn_lights(world: &mut GameWorld) {
    let mut sun = Light::directional();
    if let LightType::Directional(sun) = &mut sun.light_type {
        sun.direction = Vec3::new(0.4, -1.0, -0.6).normalize();
        sun.intensity = 1.2;
    }
    Vessel::new(world).with_component(sun).build();

    let mut point = Light::point();
    if let LightType::Point(point) = &mut point.light_type {
        point.color = LinearRgba::new(0.4, 0.6, 1.0, 1.0);
        point.intensity = 4.0;
        point.range = 6.0;
    }
    Vessel::at(world, Vec3::new(-3.5, 1.5, 1.5))
        .with_component(point)
        .build();

    let mut spot = Light::spot();
    if let LightType::Spot(spot) = &mut spot.light_type {
        spot.color = LinearRgba::new(1.0, 0.8, 0.4, 1.0);
        spot.intensity = 6.0;
    }
    Vessel::at(world, Vec3::new(2.0, 4.0, 1.5))
        .with_component(spot)
        .build();
}

/// **The lit shapes look as in their reference image.**
#[test]
fn the_lit_shapes_look_as_in_their_reference_image() {
    assert_looks_as_its_reference(&LIT_SHAPES);
}

/// Builds the scene after as many lamps as the lit forward lane shades, all out of reach.
///
/// They light nothing, so the picture is the same; but that lane has no room
/// left for the lamp of the scene, and Forward+ is the better one.
fn build_past_the_lamps_of_lit_forward(world: &mut GameWorld) {
    for lamp in 0..MAX_POINT_LIGHTS {
        let mut light = Light::point();
        if let LightType::Point(point) = &mut light.light_type {
            point.range = 1.0;
        }
        Vessel::at(world, Vec3::new(lamp as f32, -100.0, 0.0))
            .with_component(light)
            .build();
    }
    build(world);
}

/// **Forward+ draws what the lit forward lane draws**: it is held to the same
/// reference image, not to one of its own.
#[test]
fn forward_plus_draws_what_lit_forward_draws() {
    let on_forward_plus = Scene {
        build: build_past_the_lamps_of_lit_forward,
        levels: FORWARD_PLUS,
        ..LIT_SHAPES
    };
    assert_is_drawn_as(LIT_SHAPES.name, "lit_shapes_on_forward_plus", || {
        draw(&on_forward_plus, OffscreenAdapter::Software)
    });
}

/// **The unlit lane draws the same shapes flat**: their colour alone, before the sky.
#[test]
fn the_unlit_shapes_look_as_in_their_reference_image() {
    assert_looks_as_its_reference(&Scene {
        name: "unlit_shapes",
        levels: UNLIT,
        ..LIT_SHAPES
    });
}
