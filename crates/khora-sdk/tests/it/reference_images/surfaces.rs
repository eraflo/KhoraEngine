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

//! What a surface can say of itself besides its colour: that it shines, is cut
//! out, is hidden from the sky, reflects more or less, is coloured by its
//! vertices; and what a transform does to it: stretched, mirrored.

use super::scene::{add_texture, spawn_camera, spawn_lamps_out_of_reach, Scene, LIT};
use super::{assert_is_drawn_the_same_on_forward_plus, assert_looks_as_its_reference};
use khora_sdk::khora_core::renderer::api::gpu_scene::create_cube;
use khora_sdk::prelude::ecs::{Light, LightType};
use khora_sdk::prelude::materials::{AlphaMode, StandardMaterial};
use khora_sdk::prelude::math::{LinearRgba, Quaternion, Vec3, Vec4};
use khora_sdk::{spawn_cube_at, spawn_sphere, GameWorld, Vessel};

/// The scene, on the lane most games are drawn by.
const SURFACES: Scene = Scene {
    name: "surfaces",
    build,
    provide: |_| {},
    levels: LIT,
};

fn build(world: &mut GameWorld) {
    spawn_camera(world, Vec3::new(0.0, 0.0, 6.5), 0.0);
    let mut sun = Light::directional();
    if let LightType::Directional(sun) = &mut sun.light_type {
        sun.direction = Vec3::new(0.5, -0.7, -0.6).normalize();
        sun.intensity = 2.0;
    }
    Vessel::new(world).with_component(sun).build();

    spawn_textured_spheres(world);
    spawn_cut_out(world);
    spawn_coloured_by_its_vertices(world);
    spawn_stretched_and_mirrored(world);
}

/// Spawns the upper row: a sphere that shines, one hidden from the sky, two that reflect by a texture.
fn spawn_textured_spheres(world: &mut GameWorld) {
    // Bands across the sphere: lit ones between dark ones.
    let bands = add_texture(world, 64, |_, y| match y / 8 % 2 {
        0 => [255, 255, 255, 255],
        _ => [0, 0, 0, 255],
    });
    // The strength of a reflection is read from alpha.
    let strength = add_texture(world, 64, |x, _| match x / 8 % 2 {
        0 => [255, 255, 255, 255],
        _ => [255, 255, 255, 0],
    });
    let tints = add_texture(world, 64, |x, _| match x / 8 % 2 {
        0 => [255, 40, 40, 255],
        _ => [40, 255, 40, 255],
    });
    let grey = StandardMaterial {
        base_color: LinearRgba::new(0.3, 0.3, 0.35, 1.0),
        roughness: 0.5,
        ..Default::default()
    };
    let dark = StandardMaterial {
        base_color: LinearRgba::new(0.02, 0.02, 0.02, 1.0),
        roughness: 0.3,
        ..Default::default()
    };
    let spheres = [
        StandardMaterial {
            emissive: LinearRgba::new(0.9, 0.35, 0.05, 1.0),
            emissive_texture: Some(bands),
            ..grey.clone()
        },
        StandardMaterial {
            occlusion_map: Some(bands),
            ..grey
        },
        StandardMaterial {
            specular_texture: Some(strength),
            ..dark.clone()
        },
        StandardMaterial {
            specular_color: LinearRgba::new(8.0, 8.0, 8.0, 1.0),
            specular_color_texture: Some(tints),
            ..dark
        },
    ];
    for (material, column) in spheres.into_iter().zip([-2.7_f32, -0.9, 0.9, 2.7]) {
        let material = world.add_material(material);
        spawn_sphere(world, 0.75, 32, 16)
            .at_position(Vec3::new(column, 1.1, 0.0))
            .with_component(material)
            .build();
    }
}

/// Spawns a cube with holes: the sky is seen through it, its far faces being seen from behind.
fn spawn_cut_out(world: &mut GameWorld) {
    let holes = add_texture(world, 32, |x, y| match (x / 8 + y / 8) % 2 {
        0 => [90, 200, 90, 255],
        _ => [90, 200, 90, 0],
    });
    let lattice = world.add_material(StandardMaterial {
        base_color_texture: Some(holes),
        alpha_mode: AlphaMode::Mask(0.5),
        ..Default::default()
    });
    spawn_cube_at(world, Vec3::new(-2.7, -1.1, 0.0), 1.1)
        .with_rotation(Quaternion::from_axis_angle(Vec3::Y, 0.6))
        .with_component(lattice)
        .build();
}

/// Spawns a white cube each corner of which has a colour of its own.
fn spawn_coloured_by_its_vertices(world: &mut GameWorld) {
    let mut cube = create_cube(1.1);
    cube.colors = Some(
        (cube.positions.iter())
            .map(|at| Vec4::new(at.x + 0.5, at.y + 0.5, at.z + 0.5, 1.0))
            .collect(),
    );
    let cube = world.add_asset(cube).expect("the engine keeps meshes");
    let white = world.add_material(StandardMaterial::default());
    Vessel::at(world, Vec3::new(-0.9, -1.1, 0.0))
        .with_rotation(Quaternion::from_axis_angle(Vec3::Y, 0.6))
        .with_component(cube)
        .with_component(white)
        .build();
}

/// Spawns a flattened sphere, and a cube turned inside out by a negative scale.
fn spawn_stretched_and_mirrored(world: &mut GameWorld) {
    let clay = world.add_material(StandardMaterial {
        base_color: LinearRgba::new(0.7, 0.35, 0.2, 1.0),
        roughness: 0.4,
        ..Default::default()
    });
    spawn_sphere(world, 0.75, 32, 16)
        .at_position(Vec3::new(0.9, -1.1, 0.0))
        .with_scale(Vec3::new(1.0, 0.35, 1.0))
        .with_component(clay)
        .build();

    // One corner of the texture alone is dark: it tells left from right.
    let corner = add_texture(world, 8, |x, y| match (x < 4, y < 4) {
        (true, true) => [30, 60, 140, 255],
        _ => [220, 220, 220, 255],
    });
    let marked = world.add_material(StandardMaterial {
        base_color_texture: Some(corner),
        ..Default::default()
    });
    spawn_cube_at(world, Vec3::new(2.7, -1.1, 0.0), 1.1)
        .with_rotation(Quaternion::from_axis_angle(Vec3::Y, 0.6))
        .with_scale(Vec3::new(-1.0, 1.0, 1.0))
        .with_component(marked)
        .build();
}

/// **Each kind of surface looks as in the reference image.**
#[test]
fn the_surfaces_look_as_in_their_reference_image() {
    assert_looks_as_its_reference(&SURFACES);
}

/// **Forward+ draws them the same**, held to the same reference image.
#[test]
fn forward_plus_draws_the_same_surfaces() {
    assert_is_drawn_the_same_on_forward_plus(&Scene {
        build: |world| {
            spawn_lamps_out_of_reach(world);
            build(world);
        },
        ..SURFACES
    });
}
