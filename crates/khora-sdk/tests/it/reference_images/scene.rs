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

//! A scene to draw: what builds it, and the levels its families are held at.

use khora_sdk::khora_core::asset::AssetUUID;
use khora_sdk::khora_core::renderer::api::resource::{
    CpuTexture, SampleCount, TextureDimension, TextureFormat, TextureUsage,
};
use khora_sdk::khora_core::renderer::light::MAX_POINT_LIGHTS;
use khora_sdk::prelude::ecs::{Camera, Light, LightType};
use khora_sdk::prelude::math::{Extent3D, Quaternion, Vec3};
use khora_sdk::{
    AgentId, EngineApp, FrameTarget, GameWorld, InputEvent, PhaseProvider, Runtime, StrategyId,
    Vessel, WindowConfig,
};

/// A still scene, named as its images are.
pub struct Scene {
    /// The name its images are kept under.
    pub name: &'static str,
    /// Spawns what the scene holds, its camera included.
    pub build: fn(&mut GameWorld),
    /// Installs what the scene takes from the runtime rather than from the world.
    pub provide: fn(&mut Runtime),
    /// The level each family that has several is held at.
    pub levels: Levels,
}

/// The level some families are held at.
pub type Levels = &'static [(AgentId, StrategyId)];

/// Lit by the forward lane, the shadows at their finest.
pub const LIT: Levels = &[
    (AgentId::new("renderer"), StrategyId::Balanced),
    (AgentId::new("shadows"), StrategyId::HighPerformance),
];

/// Lit by the lane that sorts the lights by screen tile, the shadows at their finest.
pub const FORWARD_PLUS: Levels = &[
    (AgentId::new("renderer"), StrategyId::HighPerformance),
    (AgentId::new("shadows"), StrategyId::HighPerformance),
];

/// Drawn by the lane that reads no light.
pub const UNLIT: Levels = &[
    (AgentId::new("renderer"), StrategyId::LowPower),
    (AgentId::new("shadows"), StrategyId::HighPerformance),
];

/// The application that shows one scene and nothing else.
pub struct SceneApp {
    build: fn(&mut GameWorld),
    provide: fn(&mut Runtime),
}

impl SceneApp {
    /// Returns the application showing `scene`.
    pub fn showing(scene: &Scene) -> Self {
        Self {
            build: scene.build,
            provide: scene.provide,
        }
    }
}

impl PhaseProvider for SceneApp {}

impl EngineApp for SceneApp {
    fn window_config() -> WindowConfig {
        WindowConfig::default()
    }

    fn new() -> Self {
        Self {
            build: |_| {},
            provide: |_| {},
        }
    }

    fn setup(&mut self, world: &mut GameWorld, _runtime: &Runtime) {
        (self.build)(world);
    }

    /// Aims for one frame a second: a software adapter is slow, and a target it
    /// misses would press the engine to leave the levels the scene is held at.
    fn provide(&self, runtime: &mut Runtime) {
        runtime.resources.insert(FrameTarget::Rate(1.0));
        (self.provide)(runtime);
    }

    fn update(&mut self, _world: &mut GameWorld, _inputs: &[InputEvent]) {}
}

/// Spawns the scene's camera at `position`, looking along -Z, its rest direction, and `down` radians below it.
pub fn spawn_camera(world: &mut GameWorld, position: Vec3, down: f32) {
    Vessel::at(world, position)
        .with_component(Camera::new_perspective(
            std::f32::consts::FRAC_PI_4,
            0.1,
            100.0,
        ))
        .with_rotation(Quaternion::from_axis_angle(Vec3::X, -down))
        .build();
}

/// Spawns one lamp more than the lit forward lane shades, all out of reach.
///
/// They light nothing, so the picture is the same; but that lane would leave
/// one out, and the lane that sorts them by tile is the better one.
pub fn spawn_lamps_out_of_reach(world: &mut GameWorld) {
    for lamp in 0..=MAX_POINT_LIGHTS {
        let mut light = Light::point();
        if let LightType::Point(point) = &mut light.light_type {
            point.range = 1.0;
        }
        Vessel::at(world, Vec3::new(lamp as f32, -100.0, 0.0))
            .with_component(light)
            .build();
    }
}

/// Adds to `world` a texture of `side` × `side` texels, each given by `texel(x, y)`.
pub fn add_texture(world: &mut GameWorld, side: u32, texel: fn(u32, u32) -> [u8; 4]) -> AssetUUID {
    let pixels = (0..side * side)
        .flat_map(|i| texel(i % side, i / side))
        .collect();
    world
        .add_asset(CpuTexture {
            pixels,
            size: Extent3D {
                width: side,
                height: side,
                depth_or_array_layers: 1,
            },
            // The slot of the material that names it says how it is read.
            format: TextureFormat::Rgba8Unorm,
            mip_level_count: 1,
            sample_count: SampleCount::X1,
            dimension: TextureDimension::D2,
            usage: TextureUsage::TEXTURE_BINDING | TextureUsage::COPY_DST,
        })
        .expect("the engine keeps textures")
        .uuid()
}
