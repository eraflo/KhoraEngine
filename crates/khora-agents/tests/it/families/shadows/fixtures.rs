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

//! The bus the shadow agent runs over, and the atlases it makes.

use khora_core::lane::io::FrameId;
use khora_core::lane::LaneBus;
use khora_core::math::{Mat4, Vec3};
use khora_core::renderer::api::resource::TextureFormat;
use khora_core::renderer::light::{DirectionalLight, LightType};
use khora_data::flow::{ShadowMatrices, ShadowView};
use khora_data::render::{ExtractedLight, RenderWorld};
use khora_testkit::{FakeGpu, GpuKind, GpuObject};

const MIB: u64 = 1024 * 1024;

/// The graphics memory each shadow level holds, cheapest first.
pub const LEVEL_MEMORY: [u64; 3] = [
    4 * MIB + 3 * MIB / 2,
    16 * MIB + 6 * MIB,
    64 * MIB + 24 * MIB,
];

/// Returns the sides of the depth textures `device` made, sorted: the atlases.
pub fn atlas_sides(device: &FakeGpu) -> Vec<u32> {
    let textures = device.made_of(GpuKind::Texture).into_iter();
    let mut sides: Vec<u32> = textures
        .filter_map(|made| match made.object {
            GpuObject::Texture {
                size,
                format: TextureFormat::Depth32Float,
                ..
            } => Some(size.width),
            _ => None,
        })
        .collect();
    sides.sort_unstable();
    sides
}

/// A bus for frame 1, holding what the render and shadow Flows publish for a
/// scene with one shadowed sun.
pub fn bus_with_a_sun() -> LaneBus {
    let mut bus = LaneBus::new();
    bus.set_frame(FrameId(1));
    let mut render_world = RenderWorld::new();
    render_world.lights.push(ExtractedLight {
        light_type: LightType::Directional(DirectionalLight {
            shadow_enabled: true,
            ..Default::default()
        }),
        position: Vec3::new(0.0, 20.0, 0.0),
        direction: Vec3::new(0.0, -1.0, 0.0),
        shadow_view_proj: Mat4::IDENTITY,
        shadow_atlas_index: None,
    });
    let mut shadows = ShadowView {
        light_count: 1,
        ..ShadowView::default()
    };
    shadows.matrices.insert(
        0,
        ShadowMatrices::Single(Mat4::from_translation(Vec3::new(1.0, 0.0, 0.0))),
    );
    bus.publish(render_world);
    bus.publish(shadows);
    bus
}
