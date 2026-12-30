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

//! What a scene that fails leaves for `cargo xtask accept-render` to take.

use super::drawn_image::{Image, SIZE};
use super::{assert_is_drawn_as, assert_is_drawn_as_its_reference};
use std::panic::{catch_unwind, UnwindSafe};
use std::path::{Path, PathBuf};

/// The folder where `accept-render` looks for a scene's image, removed when dropped.
struct RenderFolder(PathBuf);

impl RenderFolder {
    /// Returns the folder of `scene`, holding nothing.
    fn emptied(scene: &str) -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let folder = Self(root.join("target/render").join(scene));
        let _ = std::fs::remove_dir_all(&folder.0);
        folder
    }

    fn got_png(&self) -> PathBuf {
        self.0.join("got.png")
    }
}

impl Drop for RenderFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Returns an image of one grey.
fn grey(level: u8) -> Image {
    let pixels = (SIZE.width * SIZE.height) as usize;
    Image::new([level, level, level, 255].repeat(pixels))
}

/// Checks the scene named `scene`, drawn by `draw`, and returns what the panic says.
fn failure_of(scene: &str, draw: impl FnOnce() -> Image + UnwindSafe) -> String {
    let panic = catch_unwind(|| assert_is_drawn_as_its_reference(scene, draw))
        .expect_err("the scene fails");
    match panic.downcast::<String>() {
        Ok(message) => *message,
        Err(panic) => panic.downcast_ref::<&str>().unwrap_or(&"").to_string(),
    }
}

/// **An image of an earlier run is not left as the last one drawn** when the
/// scene breaks before it draws: accepting it would accept another picture.
#[test]
fn a_scene_that_breaks_before_it_draws_leaves_no_image_to_accept() {
    let scene = "breaks_before_it_draws";
    let folder = RenderFolder::emptied(scene);
    std::fs::create_dir_all(&folder.0).expect("the folder is made");
    grey(9).save(&folder.got_png());

    let message = failure_of(scene, || panic!("the scene does not build"));

    assert_eq!(message, "the scene does not build");
    assert!(
        !folder.got_png().exists(),
        "the image of the earlier run is still there to accept"
    );
}

/// **A scene that does not look as its reference fails its test**, and its
/// image is where `accept-render` takes it.
#[test]
fn a_scene_without_a_reference_fails_and_leaves_its_image_to_accept() {
    let scene = "has_no_reference_yet";
    let folder = RenderFolder::emptied(scene);

    let message = failure_of(scene, || grey(100));

    assert!(
        message.contains("cargo xtask accept-render has_no_reference_yet"),
        "{message}"
    );
    assert!(folder.got_png().exists(), "{message}");
}

/// **The command a failure gives accepts the picture it shows**, or there is
/// none: a scene held to another's reference left its own image elsewhere, and
/// the command would take the other scene's, drawn by an earlier run.
#[test]
fn a_scene_held_to_anothers_reference_gives_no_command_that_accepts_another_picture() {
    let (reference, scene) = ("lit_shapes", "held_to_the_lit_shapes");
    let folder = RenderFolder::emptied(scene);

    let panic = catch_unwind(|| assert_is_drawn_as(reference, scene, || grey(100)))
        .expect_err("a grey is not the lit shapes");

    assert!(folder.got_png().exists(), "the image drawn is kept");
    let message = panic.downcast::<String>().expect("what differs");
    let Some((_, accepted)) = message.split_once("cargo xtask accept-render ") else {
        return;
    };
    let accepted: String = (accepted.chars())
        .take_while(|c| *c == '_' || c.is_alphanumeric())
        .collect();
    let taken = folder.0.with_file_name(&accepted).join("got.png");
    assert!(
        Image::open(&taken).is_ok_and(|taken| taken == grey(100)),
        "`accept-render {accepted}` takes {}, not the image drawn:\n{message}",
        taken.display()
    );
}
