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
//! the scenes are drawn on Windows only. With `KHORA_RENDER_ADAPTER=native` they
//! are drawn on the machine's own card instead, and held less tightly to the
//! same images.

mod compared_images;
mod comparison;
mod drawn_image;
mod editor_overlays;
mod glass_before_the_sky;
mod images_drawn_on_a_card;
mod images_left_to_accept;
mod interface_text;
mod lit_shapes;
mod rendering;
mod scene;
mod shadows;
mod surfaces;

use comparison::Bars;
use khora_sdk::OffscreenAdapter;
use std::ffi::OsStr;
use std::path::Path;

/// The variable that asks for the scenes to be drawn on the machine's own card.
const ADAPTER_ASKED: &str = "KHORA_RENDER_ADAPTER";

/// Returns the adapter `asked`, the value of [`ADAPTER_ASKED`], names: WARP when it names none.
///
/// # Panics
///
/// Panics when it is neither empty nor `native`, naming the variable and the value.
fn adapter_asked(asked: Option<&str>) -> OffscreenAdapter {
    match asked {
        None | Some("") => OffscreenAdapter::Software,
        Some("native") => OffscreenAdapter::Native,
        Some(other) => panic!(
            "{ADAPTER_ASKED} is `{other}`: set it to `native` to draw on this machine's card, \
             or leave it out to draw on WARP"
        ),
    }
}

/// Draws `scene` on the adapter asked for and compares it with the reference image that has its name.
///
/// # Panics
///
/// Panics when they differ, saying by how much and where to look.
fn assert_looks_as_its_reference(scene: &scene::Scene) {
    assert_is_drawn_from(scene, scene.name);
}

/// Draws `scene` by the Forward+ lane and compares it with the reference image that has its name.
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
    assert_is_drawn_from(&on_forward_plus, &format!("{}_on_forward_plus", scene.name));
}

/// Draws `scene` on the adapter asked for and compares it with its reference, its own images kept under `name`.
fn assert_is_drawn_from(scene: &scene::Scene, name: &str) {
    let asked = std::env::var_os(ADAPTER_ASKED);
    let adapter = adapter_asked(asked.as_deref().map(OsStr::to_string_lossy).as_deref());
    assert_is_drawn_on(adapter, scene.name, name, || {
        rendering::draw(scene, adapter)
    });
}

/// Compares what `draw` gives on WARP with the reference image of the scene named `scene`.
///
/// # Panics
///
/// Panics when they differ, saying by how much and where to look.
fn assert_is_drawn_as_its_reference(scene: &str, draw: impl FnOnce() -> drawn_image::Image) {
    assert_is_drawn_as(scene, scene, draw);
}

/// Compares what `draw` gives on WARP with the image `reference`, its own images kept under `name`.
///
/// # Panics
///
/// Panics when they differ, saying by how much and where to look.
fn assert_is_drawn_as(reference: &str, name: &str, draw: impl FnOnce() -> drawn_image::Image) {
    assert_is_drawn_on(OffscreenAdapter::Software, reference, name, draw);
}

/// Compares what `draw` gives on `adapter` with the image `reference`, its own images kept under `name`.
///
/// Those of a card are kept apart from WARP's, where `cargo xtask accept-render`
/// finds none. The images of an earlier run on `adapter` are removed first: a
/// scene that breaks before it is drawn leaves none that could be accepted.
///
/// # Panics
///
/// Panics when they differ by more than `adapter` allows, saying by how much and where to look.
fn assert_is_drawn_on(
    adapter: OffscreenAdapter,
    reference: &str,
    name: &str,
    draw: impl FnOnce() -> drawn_image::Image,
) {
    let on_warp = matches!(adapter, OffscreenAdapter::Software);
    let is_its_own = reference == name;
    let crate_folder = Path::new(env!("CARGO_MANIFEST_DIR"));
    let reference = crate_folder
        .join("tests")
        .join("it")
        .join("reference_images")
        .join(reference)
        .with_extension("png");
    let repository = (crate_folder.ancestors().nth(2)).expect("the crate lies in the repository");
    let mut out = repository.join("target").join("render");
    if !on_warp {
        out.push("card");
    }
    out.push(name);
    if out.exists() {
        std::fs::remove_dir_all(&out).expect("the images of the earlier run are removed");
    }
    let compared = match (on_warp, is_its_own) {
        (true, true) => comparison::compare(&reference, &draw(), &out),
        // The picture is another scene's to accept.
        (true, false) => comparison::compare_with(&reference, &draw(), &out, Bars::ON_WARP),
        (false, _) => comparison::compare_with(&reference, &draw(), &out, Bars::ON_A_CARD),
    };
    if let Err(why) = compared {
        panic!("{why}");
    }
}
