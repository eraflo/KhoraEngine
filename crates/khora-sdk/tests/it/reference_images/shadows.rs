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

//! Shadows of a sun and a spot light, on a chequered ground that goes far
//! enough for its texture to be read at every mip level.

use super::scene::{add_texture, spawn_camera, spawn_lamps_out_of_reach, Scene, LIT};
use super::{assert_is_drawn_the_same_on_forward_plus, assert_looks_as_its_reference};
use khora_sdk::prelude::ecs::{DirectionalLight, Light, LightType, SpotLight};
use khora_sdk::prelude::materials::StandardMaterial;
use khora_sdk::prelude::math::{LinearRgba, Quaternion, Vec3};
use khora_sdk::{spawn_cube_at, spawn_plane, spawn_sphere, GameWorld, Vessel};

/// The scene, on the lane most games are drawn by.
const SHADOWS: Scene = Scene {
    name: "shadows",
    build,
    provide: |_| {},
    levels: LIT,
};

fn build(world: &mut GameWorld) {
    spawn_camera(world, Vec3::new(0.0, 1.8, 6.0), 0.2);
    spawn_lights(world);

    let checker = add_texture(world, 256, |x, y| match (x / 8 + y / 8) % 2 {
        0 => [200, 200, 200, 255],
        _ => [110, 110, 120, 255],
    });
    // Green is the roughness: bands of polished ground between rough ones.
    let polish = add_texture(world, 256, |x, _| match x / 32 % 2 {
        0 => [0, 230, 0, 255],
        _ => [0, 90, 0, 255],
    });
    let ground = world.add_material(StandardMaterial {
        base_color_texture: Some(checker),
        metallic_roughness_texture: Some(polish),
        roughness: 1.0,
        ..Default::default()
    });
    spawn_plane(world, 40.0, 0.0).with_component(ground).build();

    let clay = world.add_material(StandardMaterial {
        base_color: LinearRgba::new(0.7, 0.35, 0.2, 1.0),
        roughness: 0.8,
        ..Default::default()
    });
    spawn_sphere(world, 0.6, 32, 16)
        .at_position(Vec3::new(-1.8, 0.6, 0.0))
        .with_component(clay.clone())
        .build();
    // Off the ground: its shadow is apart from it.
    spawn_cube_at(world, Vec3::new(0.2, 1.1, 0.0), 0.8)
        .with_rotation(Quaternion::from_axis_angle(Vec3::Y, 0.5))
        .with_component(clay.clone())
        .build();
    spawn_cube_at(world, Vec3::new(2.2, 0.5, 0.0), 1.0)
        .with_component(clay)
        .build();
}

fn spawn_lights(world: &mut GameWorld) {
    let sun = DirectionalLight {
        direction: Vec3::new(0.5, -1.0, -0.4).normalize(),
        intensity: 2.5,
        shadow_enabled: true,
        // Large enough to move the shadow: a smaller one could be lost unseen,
        // the shadow pass has a bias of its own.
        shadow_bias: 0.0025,
        shadow_normal_bias: 0.03,
        ..Default::default()
    };
    Vessel::new(world)
        .with_component(Light::new(LightType::Directional(sun)))
        .build();

    let spot = SpotLight {
        color: LinearRgba::new(1.0, 0.7, 0.3, 1.0),
        intensity: 12.0,
        range: 12.0,
        shadow_enabled: true,
        shadow_bias: 0.0005,
        shadow_normal_bias: 0.02,
        ..Default::default()
    };
    Vessel::at(world, Vec3::new(2.4, 4.0, 1.2))
        .with_component(Light::new(LightType::Spot(spot)))
        .build();
}

/// **The sun and a spot light cast their shadows as in the reference image.**
#[test]
fn the_shadows_look_as_in_their_reference_image() {
    assert_looks_as_its_reference(&SHADOWS);
}

/// **Forward+ draws them the same**, held to the same reference image.
#[test]
fn forward_plus_draws_the_same_shadows() {
    assert_is_drawn_the_same_on_forward_plus(&Scene {
        build: |world| {
            spawn_lamps_out_of_reach(world);
            build(world);
        },
        ..SHADOWS
    });
}
