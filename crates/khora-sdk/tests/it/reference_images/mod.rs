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

//! Small still scenes drawn by the whole engine, without a window.
//!
//! Each scene is a module of its own. It is drawn on WARP, the software adapter
//! that ships with Windows: another system has another rasteriser, or none, so
//! the scenes are drawn on Windows only.

mod compared_images;
mod comparison;
mod drawn_image;
mod editor_overlays;
mod glass_before_the_sky;
mod images_left_to_accept;
mod interface_text;
mod lit_shapes;
mod rendering;
mod scene;
mod shadows;
mod surfaces;

use khora_sdk::OffscreenAdapter;
use std::path::Path;

/// Draws `scene` on WARP and compares it with the reference image that has its name.
///
/// # Panics
///
/// Panics when they differ, saying by how much and where to look.
fn assert_looks_as_its_reference(scene: &scene::Scene) {
    assert_is_drawn_as_its_reference(scene.name, || {
        rendering::draw(scene, OffscreenAdapter::Software)
    });
}

/// Draws `scene` on WARP by the Forward+ lane and compares it with the reference image that has its name.
///
/// The scene holds more lamps than the lit forward lane shades
/// ([`scene::spawn_lamps_out_of_reach`]): with fewer, that lane is taken instead.
///
/// # Panics
///
/// Panics when they differ, saying by how much and where to look.
fn assert_is_drawn_the_same_on_forward_plus(scene: &scene::Scene) {
    let on_forward_plus = scene::Scene {
        levels: scene::FORWARD_PLUS,
        ..*scene
    };
    let name = format!("{}_on_forward_plus", scene.name);
    assert_is_drawn_as(scene.name, &name, || {
        rendering::draw(&on_forward_plus, OffscreenAdapter::Software)
    });
}

/// Compares what `draw` gives with the reference image of the scene named `scene`.
///
/// # Panics
///
/// Panics when they differ, saying by how much and where to look.
fn assert_is_drawn_as_its_reference(scene: &str, draw: impl FnOnce() -> drawn_image::Image) {
    assert_is_drawn_as(scene, scene, draw);
}

/// Compares what `draw` gives with the image `reference`, its own images kept under `name`.
///
/// The images of an earlier run are removed first: a scene that breaks before
/// it is drawn leaves none that could be accepted.
///
/// # Panics
///
/// Panics when they differ, saying by how much and where to look.
fn assert_is_drawn_as(reference: &str, name: &str, draw: impl FnOnce() -> drawn_image::Image) {
    let is_its_own = reference == name;
    let crate_folder = Path::new(env!("CARGO_MANIFEST_DIR"));
    let reference = crate_folder
        .join("tests")
        .join("it")
        .join("reference_images")
        .join(reference)
        .with_extension("png");
    let repository = (crate_folder.ancestors().nth(2)).expect("the crate lies in the repository");
    let out = repository.join("target").join("render").join(name);
    if out.exists() {
        std::fs::remove_dir_all(&out).expect("the images of the earlier run are removed");
    }
    let compared = if is_its_own {
        comparison::compare(&reference, &draw(), &out)
    } else {
        // The picture is another scene's to accept.
        comparison::compare_with(&reference, &draw(), &out)
    };
    if let Err(why) = compared {
        panic!("{why}");
    }
}
