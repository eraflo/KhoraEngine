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

//! What the editor draws over a scene: the ground grid and gizmo lines.

use super::assert_looks_as_its_reference;
use super::scene::{spawn_camera, Scene, LIT};
use khora_sdk::khora_core::lane::HostViews;
use khora_sdk::khora_data::render::{GizmoFrame, GizmoView, GridConfig, GridView};
use khora_sdk::prelude::materials::StandardMaterial;
use khora_sdk::prelude::math::{LinearRgba, Vec3};
use khora_sdk::{spawn_sphere, GameWorld, GizmoLineInstance, Runtime};
use std::sync::Arc;

fn build(world: &mut GameWorld) {
    spawn_camera(world, Vec3::new(0.0, 2.0, 5.0), 0.3);
    let grey = world.add_material(StandardMaterial {
        base_color: LinearRgba::new(0.3, 0.3, 0.3, 1.0),
        ..Default::default()
    });
    // Half in the ground: the grid stops where the sphere hides it.
    spawn_sphere(world, 1.0, 32, 16)
        .at_position(Vec3::new(0.0, 0.3, 0.0))
        .with_component(grey)
        .build();
}

fn show_overlays(runtime: &mut Runtime) {
    let views = (runtime.resources.get::<Arc<HostViews>>()).expect("the engine's host views");
    views.set(GridView(GridConfig { enabled: true }));
    // The three axes, from the sphere's centre: they are drawn over it.
    let centre = Vec3::new(0.0, 0.3, 0.0);
    let lines = [
        (Vec3::X, [1.0, 0.0, 0.0, 1.0]),
        (Vec3::Y, [0.0, 1.0, 0.0, 1.0]),
        (Vec3::Z, [0.0, 0.0, 1.0, 1.0]),
    ]
    .map(|(axis, color)| GizmoLineInstance::new(centre, centre + axis * 1.6, color));
    views.set(GizmoView(GizmoFrame {
        lines: lines.to_vec(),
    }));
}

/// **The grid and the gizmo lines are drawn as in the reference image.**
#[test]
fn the_editor_overlays_look_as_in_their_reference_image() {
    assert_looks_as_its_reference(&Scene {
        name: "editor_overlays",
        build,
        provide: show_overlays,
        levels: LIT,
    });
}
