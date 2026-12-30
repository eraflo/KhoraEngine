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

//! Interface panels, one over the other, and text at two sizes, without a camera.

use super::assert_looks_as_its_reference;
use super::scene::{Scene, LIT};
use khora_sdk::khora_data::ui::{UiBorder, UiColor, UiText, UiTransform};
use khora_sdk::prelude::math::{Vec2, Vec4};
use khora_sdk::GameWorld;

fn build(world: &mut GameWorld) {
    // The badge is spawned first and drawn over the panel: `z_index` decides.
    for (position, size, z_index, color, radius) in [
        ([200.0, 100.0], [90.0, 50.0], 1, [0.9, 0.4, 0.1, 0.8], 25.0),
        ([20.0, 20.0], [220.0, 108.0], 0, [0.1, 0.2, 0.4, 1.0], 8.0),
    ] {
        world.spawn((
            UiTransform {
                pos: Vec2::from(position),
                size: Vec2::from(size),
                z_index,
            },
            UiColor(Vec4::from(color)),
            UiBorder {
                radius,
                ..Default::default()
            },
        ));
    }
    for (position, size, content) in [
        ([32.0, 28.0], 36.0, "Khora"),
        ([32.0, 78.0], 13.0, "Small text, 0123456789"),
        ([32.0, 98.0], 13.0, "Accents: \u{e9} \u{e0} \u{fc}"),
    ] {
        world.spawn((
            UiTransform {
                pos: Vec2::from(position),
                size: Vec2::ZERO,
                z_index: 2,
            },
            // Without a colour of its own, the text's box would be white.
            UiColor(Vec4::ZERO),
            UiText {
                content: content.into(),
                size,
                color: Vec4::ONE,
                ..Default::default()
            },
        ));
    }
}

/// **Panels and text are drawn as in the reference image.**
#[test]
fn the_interface_text_looks_as_in_its_reference_image() {
    assert_looks_as_its_reference(&Scene {
        name: "interface_text",
        build,
        provide: |_| {},
        levels: LIT,
    });
}
