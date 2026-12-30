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

//! Glass before a solid shape and a sky read from an environment texture: what
//! is opaque, the sky and the glass are drawn in that order, the farthest glass first.

use super::assert_looks_as_its_reference;
use super::scene::{spawn_camera, Scene, LIT};
use khora_sdk::khora_core::asset::{AssetHandle, AssetUUID};
use khora_sdk::khora_core::renderer::api::resource::CpuTexture;
use khora_sdk::khora_core::sync::RwLockExt;
use khora_sdk::khora_data::AssetStore;
use khora_sdk::prelude::ecs::{AssetRef, Light, LightType};
use khora_sdk::prelude::materials::{AlphaMode, StandardMaterial};
use khora_sdk::prelude::math::{LinearRgba, Vec3};
use khora_sdk::{spawn_cube_at, spawn_sphere, EnvironmentMap, GameWorld, Runtime, Vessel};

fn build(world: &mut GameWorld) {
    spawn_camera(world, Vec3::new(0.0, 0.0, 5.0), 0.0);
    let mut sun = Light::directional();
    if let LightType::Directional(sun) = &mut sun.light_type {
        sun.direction = Vec3::new(0.5, -0.6, -0.6).normalize();
        sun.intensity = 2.0;
    }
    Vessel::new(world).with_component(sun).build();

    let gold = world.add_material(StandardMaterial {
        base_color: LinearRgba::new(1.0, 0.75, 0.35, 1.0),
        metallic: 1.0,
        roughness: 0.1,
        ..Default::default()
    });
    spawn_sphere(world, 0.7, 32, 16)
        .at_position(Vec3::new(2.2, 0.0, 0.0))
        .with_component(gold)
        .build();
    let brick = world.add_material(StandardMaterial {
        base_color: LinearRgba::new(0.7, 0.15, 0.1, 1.0),
        roughness: 0.9,
        ..Default::default()
    });
    spawn_cube_at(world, Vec3::new(-1.0, -0.4, -3.0), 1.2)
        .with_component(brick)
        .build();

    // Spawned from the nearest to the farthest: the lane has to sort them.
    for (position, tint) in [
        (Vec3::new(-0.5, 0.1, 0.6), [0.1, 0.8, 0.4]),
        (Vec3::new(-1.3, 0.0, -1.0), [0.9, 0.5, 0.1]),
    ] {
        let [red, green, blue] = tint;
        let glass = world.add_material(StandardMaterial {
            base_color: LinearRgba::new(red, green, blue, 0.6),
            alpha_mode: AlphaMode::Blend,
            roughness: 0.1,
            ..Default::default()
        });
        spawn_sphere(world, 0.8, 32, 16)
            .at_position(position)
            .with_component(glass)
            .build();
    }
}

/// Selects an environment made here: a dark ground, a sky that goes bluer up,
/// and one lamp, several times brighter than white, before the camera.
fn provide_sky(runtime: &mut Runtime) {
    const WIDTH: u32 = 128;
    const HEIGHT: u32 = 64;
    let texel = |x: u32, y: u32| {
        let up = 1.0 - (y as f32 + 0.5) / HEIGHT as f32;
        match (x, y) {
            (35..=37, 25..=27) => [8.0, 7.0, 5.0, 1.0],
            (_, 32..) => [0.12, 0.1, 0.08, 1.0],
            _ => [0.5 - 0.3 * up, 0.6 - 0.2 * up, 0.8, 1.0],
        }
    };
    let texels: Vec<f32> = (0..WIDTH * HEIGHT)
        .flat_map(|i| texel(i % WIDTH, i / WIDTH))
        .collect();
    let texture = CpuTexture::from_rgba32f(WIDTH, HEIGHT, &texels).expect("four values a texel");
    let sky = AssetUUID::new_v5("reference_images/sky");
    let assets = (runtime.resources.get::<AssetStore>()).expect("the engine's assets");
    (assets.store::<CpuTexture>().write_recovered()).insert(sky, AssetHandle::new(texture));
    runtime.resources.insert(EnvironmentMap {
        texture: Some(AssetRef::Made(sky)),
    });
}

/// **The sky is seen through the glass, and each glass through the one before it**, as in the reference image.
#[test]
fn the_glass_before_the_sky_looks_as_in_its_reference_image() {
    assert_looks_as_its_reference(&Scene {
        name: "glass_before_the_sky",
        build,
        provide: provide_sky,
        levels: LIT,
    });
}
