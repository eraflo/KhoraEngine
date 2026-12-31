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

//! What an image is held to when the machine's own card draws it, and where it is kept.

use super::comparison::{Bars, Difference};
use super::drawn_image::{Image, SIZE};
use super::rendering::wrong_adapter;
use super::{adapter_asked, assert_is_drawn_on};
use khora_sdk::khora_core::renderer::api::device::{
    GraphicsAdapterInfo, GraphicsBackendType, RendererDeviceType,
};
use khora_sdk::OffscreenAdapter;
use std::any::Any;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

/// How many pixels an image has.
const PIXELS: usize = (SIZE.width * SIZE.height) as usize;

/// The most that all the colour values of an image may differ by in total on a card: a mean of 0.2.
const MOST_IN_TOTAL: usize = PIXELS * 3 / 5;

/// A scene whose reference image the drawn images are held to.
const REFERENCE: &str = "lit_shapes";

/// The start of the command that accepts an image.
const ACCEPT: &str = "accept-render";

/// The folders where the images of one scene are kept, removed when dropped.
struct RenderFolders {
    on_warp: PathBuf,
    on_a_card: PathBuf,
}

impl RenderFolders {
    /// Returns the folders of `scene`, neither of which exists.
    fn removed(scene: &str) -> Self {
        let render = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/render");
        let folders = Self {
            on_warp: render.join(scene),
            on_a_card: render.join("card").join(scene),
        };
        folders.remove();
        folders
    }

    fn remove(&self) {
        let _ = std::fs::remove_dir_all(&self.on_warp);
        let _ = std::fs::remove_dir_all(&self.on_a_card);
    }
}

impl Drop for RenderFolders {
    fn drop(&mut self) {
        self.remove();
    }
}

/// Returns an image of one grey.
fn grey(level: u8) -> Image {
    Image::new([level, level, level, 255].repeat(PIXELS))
}

/// Returns the image [`REFERENCE`] is compared with.
fn reference() -> Image {
    let images = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/it/reference_images");
    Image::open(&images.join(REFERENCE).with_extension("png")).expect("the reference reads")
}

/// Returns `image` with the red of its first `count` pixels exactly `far` away.
fn with_red_away(image: &Image, count: usize, far: u8) -> Image {
    let mut rgba = image.rgba().to_vec();
    for [red, ..] in &mut rgba.as_chunks_mut::<4>().0[..count] {
        *red = if *red < 128 { *red + far } else { *red - far };
    }
    Image::new(rgba)
}

/// Leaves in `folder` the two images of an earlier failure, and returns the one drawn.
fn fail_earlier(folder: &Path) -> Image {
    std::fs::create_dir_all(folder).expect("the folder is made");
    grey(9).save(&folder.join("got.png"));
    grey(9).save(&folder.join("compare.png"));
    grey(9)
}

/// Returns the names of the files `folder` holds, sorted; none when it does not exist.
fn files_of(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .map(|entry| entry.expect("the folder reads").file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn assert_got_png_holds(folder: &Path, expected: &Image) {
    let kept = Image::open(&folder.join("got.png")).expect("got.png reads");
    assert!(kept == *expected, "another image is in {folder:?}");
}

/// Returns what a panic says.
fn message_of(panic: Box<dyn Any + Send>) -> String {
    match panic.downcast::<String>() {
        Ok(message) => *message,
        Err(panic) => panic.downcast_ref::<&str>().unwrap_or(&"").to_string(),
    }
}

/// Returns what the renderer says of an adapter of this backend and this type.
fn adapter(
    backend_type: GraphicsBackendType,
    device_type: RendererDeviceType,
) -> GraphicsAdapterInfo {
    GraphicsAdapterInfo {
        name: "Test Adapter 3000".to_owned(),
        backend_type,
        device_type,
    }
}

/// Checks that `got` is refused when `asked` is asked for, by a message that gives each of `facts`.
fn assert_is_the_wrong_adapter(asked: OffscreenAdapter, got: &GraphicsAdapterInfo, facts: &[&str]) {
    let Some(message) = wrong_adapter(asked, got) else {
        panic!("{got:?} is taken for {asked:?}");
    };
    let backend = format!("{:?}", got.backend_type);
    for fact in [got.name.as_str(), &backend].iter().chain(facts) {
        assert!(message.contains(fact), "no `{fact}` in: {message}");
    }
}

/// Holds `got`, as drawn on `adapter`, to the image `reference`, and returns what the failure says.
fn hold(adapter: OffscreenAdapter, reference: &str, name: &str, got: &Image) -> Result<(), String> {
    let draw = || got.clone();
    catch_unwind(AssertUnwindSafe(|| {
        assert_is_drawn_on(adapter, reference, name, draw);
    }))
    .map_err(message_of)
}

/// Checks that `message` gives each of `facts` and no command to accept an image.
fn assert_says_and_accepts_nothing(message: &str, facts: &[&str]) {
    for fact in facts {
        assert!(message.contains(fact), "no `{fact}` in: {message}");
    }
    assert!(!message.contains(ACCEPT), "{message}");
}

/// **A pixel counts on a card from 17 away**, on any channel and in either
/// direction; 16 away, it does not.
#[test]
fn a_pixel_counts_on_a_card_when_any_channel_is_more_than_sixteen_away() {
    let expected = Image::new([100; 4].repeat(PIXELS));
    for channel in 0..4 {
        for (value, counted) in [(83, 1), (84, 0), (116, 0), (117, 1)] {
            let mut rgba = expected.rgba().to_vec();
            rgba[channel] = value;
            let difference = Bars::ON_A_CARD.measure(&expected, &Image::new(rgba));
            assert_eq!(
                difference.pixels, counted,
                "channel {channel} at {value}: {difference:?}"
            );
        }
    }
}

/// **57 pixels too far are the same picture on a card, 58 are not**, however
/// small the mean is.
#[test]
fn fifty_seven_pixels_too_far_pass_on_a_card_and_one_more_fails() {
    let bars = Bars::ON_A_CARD;
    for (count, allowed) in [(57, true), (58, false)] {
        let difference = bars.measure(&grey(100), &with_red_away(&grey(100), count, 17));
        assert_eq!(bars.allow(difference), allowed, "{difference:?}");
    }
}

/// **A mean of 0.2 is the same picture on a card, the least above is not**,
/// though no pixel is too far.
#[test]
fn a_mean_of_a_fifth_passes_on_a_card_and_one_value_more_fails() {
    let bars = Bars::ON_A_CARD;
    for (total, allowed) in [(MOST_IN_TOTAL, true), (MOST_IN_TOTAL + 1, false)] {
        let difference = bars.measure(&grey(100), &with_red_away(&grey(100), total, 1));
        let mean = total as f64 / (PIXELS * 3) as f64;
        assert_eq!(difference, Difference { mean, pixels: 0 });
        assert_eq!(bars.allow(difference), allowed, "{difference:?}");
    }
}

/// **The same image passes on a card and fails on WARP** when only WARP's bars
/// refuse it: a card is not held to the bit.
#[test]
fn an_image_only_warps_bars_refuse_passes_on_a_card() {
    let scene = "refused_on_warp_only";
    let folders = RenderFolders::removed(scene);
    let got = with_red_away(&reference(), 200, 16);

    assert_eq!(
        hold(OffscreenAdapter::Native, REFERENCE, scene, &got),
        Ok(())
    );
    assert_got_png_holds(&folders.on_a_card, &got);

    let message =
        hold(OffscreenAdapter::Software, REFERENCE, scene, &got).expect_err("WARP's bars refuse");
    assert_says_and_accepts_nothing(&message, &["at most 0.1", "more than 1 away", "at most 57"]);
}

/// **WARP draws unless `native` is asked for**, an empty value asking for nothing.
#[test]
fn only_native_asks_for_the_machines_own_card() {
    assert_eq!(adapter_asked(None), OffscreenAdapter::Software);
    assert_eq!(adapter_asked(Some("")), OffscreenAdapter::Software);
    assert_eq!(adapter_asked(Some("native")), OffscreenAdapter::Native);
}

/// **A value that names no adapter is refused, never taken for WARP**: the
/// message gives the variable, the value and the one that is known.
#[test]
fn an_unknown_adapter_is_refused_by_a_message_that_names_the_known_one() {
    for asked in ["Native ", "vulkan", "software", "NATIVE", " "] {
        let message = catch_unwind(|| adapter_asked(Some(asked)))
            .map_err(message_of)
            .expect_err(asked);
        for fact in ["KHORA_RENDER_ADAPTER", asked, "native"] {
            assert!(message.contains(fact), "no `{fact}` in: {message}");
        }
    }
}

/// **What a card draws is kept apart, and WARP's images are left alone**,
/// whether the scene passes or fails: `accept-render` takes none of a card.
#[test]
fn the_images_of_a_card_never_touch_the_ones_left_to_accept() {
    let scene = "drawn_on_a_card";
    let folders = RenderFolders::removed(scene);

    let refused = hold(OffscreenAdapter::Native, REFERENCE, scene, &grey(100))
        .expect_err("a grey is not the lit shapes");
    assert_eq!(
        files_of(&folders.on_a_card),
        ["compare.png", "got.png"],
        "{refused}"
    );
    assert_got_png_holds(&folders.on_a_card, &grey(100));
    assert!(!folders.on_warp.exists(), "a folder was made for WARP");

    let drawn_on_warp = fail_earlier(&folders.on_warp);
    for got in [grey(100), reference()] {
        let _ = hold(OffscreenAdapter::Native, REFERENCE, scene, &got);
        assert_got_png_holds(&folders.on_a_card, &got);
        assert_eq!(files_of(&folders.on_warp), ["compare.png", "got.png"]);
        assert_got_png_holds(&folders.on_warp, &drawn_on_warp);
    }
    assert_eq!(files_of(&folders.on_a_card), ["got.png"]);
}

/// **A failure on a card gives the bars of a card and where to look**, and no
/// command to accept the image.
#[test]
fn a_failure_on_a_card_gives_the_bars_of_a_card() {
    let scene = "too_far_on_a_card";
    let _folders = RenderFolders::removed(scene);
    let got = with_red_away(&reference(), 1728, 100);

    let message = hold(OffscreenAdapter::Native, REFERENCE, scene, &got)
        .expect_err("a card's bars refuse it");

    assert_says_and_accepts_nothing(
        &message,
        &[
            "1728",
            "at most 0.2",
            "more than 16 away",
            "at most 57",
            "compare.png",
        ],
    );
}

/// **A card never gives a scene its reference**: without one the scene fails
/// there, with no command to accept its image.
#[test]
fn a_scene_without_a_reference_fails_on_a_card_and_gives_no_command_to_accept() {
    let scene = "has_no_reference_on_a_card";
    let folders = RenderFolders::removed(scene);

    let message = hold(OffscreenAdapter::Native, scene, scene, &grey(100))
        .expect_err("there is nothing to compare with");

    assert_says_and_accepts_nothing(&message, &[scene, "no reference image", "got.png"]);
    assert_got_png_holds(&folders.on_a_card, &grey(100));
}

/// **On WARP a scene leaves its image where `accept-render` takes it**, with
/// the command when it has no reference; the images of a card are left alone.
#[test]
fn a_scene_on_warp_leaves_its_image_to_accept_and_those_of_a_card_alone() {
    let scene = "drawn_on_warp";
    let folders = RenderFolders::removed(scene);
    let drawn_on_a_card = fail_earlier(&folders.on_a_card);

    let passed = hold(OffscreenAdapter::Software, REFERENCE, scene, &reference());
    assert_eq!(passed, Ok(()));
    assert_eq!(files_of(&folders.on_warp), ["got.png"]);
    assert_got_png_holds(&folders.on_warp, &reference());

    let message = hold(OffscreenAdapter::Software, scene, scene, &grey(100))
        .expect_err("there is nothing to compare with");
    assert!(
        message.contains("cargo xtask accept-render drawn_on_warp"),
        "{message}"
    );
    assert_got_png_holds(&folders.on_warp, &grey(100));

    assert_eq!(files_of(&folders.on_a_card), ["compare.png", "got.png"]);
    assert_got_png_holds(&folders.on_a_card, &drawn_on_a_card);
}

/// **A scene that breaks on a card before it draws leaves no image of an
/// earlier run there**, and WARP's images are left alone.
#[test]
fn a_scene_that_breaks_on_a_card_leaves_no_earlier_image_and_warps_alone() {
    let scene = "breaks_on_a_card";
    let folders = RenderFolders::removed(scene);
    fail_earlier(&folders.on_a_card);
    let drawn_on_warp = fail_earlier(&folders.on_warp);

    let broken = catch_unwind(|| {
        assert_is_drawn_on(OffscreenAdapter::Native, REFERENCE, scene, || {
            panic!("the scene does not build")
        });
    });

    assert_eq!(
        broken.map_err(message_of),
        Err("the scene does not build".to_owned())
    );
    assert!(files_of(&folders.on_a_card).is_empty());
    assert_eq!(files_of(&folders.on_warp), ["compare.png", "got.png"]);
    assert_got_png_holds(&folders.on_warp, &drawn_on_warp);
}

/// **A card is any adapter on Vulkan that is not a software one**, one whose
/// type is not known included.
#[test]
fn every_adapter_on_vulkan_that_is_not_software_is_a_card() {
    for device_type in [
        RendererDeviceType::DiscreteGpu,
        RendererDeviceType::IntegratedGpu,
        RendererDeviceType::VirtualGpu,
        RendererDeviceType::Unknown,
    ] {
        let got = adapter(GraphicsBackendType::Vulkan, device_type);
        assert_eq!(
            wrong_adapter(OffscreenAdapter::Native, &got),
            None,
            "{got:?}"
        );
    }
}

/// **A card reached by another API than Vulkan is refused**: it is not what
/// players get, and the scenes would pass without having tried that.
#[test]
fn a_card_that_is_not_on_vulkan_is_refused() {
    for backend_type in [
        GraphicsBackendType::Dx12,
        GraphicsBackendType::Dx11,
        GraphicsBackendType::OpenGL,
        GraphicsBackendType::Unknown,
    ] {
        let got = adapter(backend_type, RendererDeviceType::DiscreteGpu);
        let facts = ["KHORA_RENDER_ADAPTER", "Vulkan"];
        assert_is_the_wrong_adapter(OffscreenAdapter::Native, &got, &facts);
    }
}

/// **A software adapter is never taken for a card**, on Vulkan either.
#[test]
fn a_software_adapter_is_refused_when_a_card_is_asked_for() {
    for backend_type in [GraphicsBackendType::Dx12, GraphicsBackendType::Vulkan] {
        let got = adapter(backend_type, RendererDeviceType::Cpu);
        let facts = ["KHORA_RENDER_ADAPTER", "Vulkan"];
        assert_is_the_wrong_adapter(OffscreenAdapter::Native, &got, &facts);
    }
}

/// **Only a software adapter is taken for WARP**, whatever its API: the bars
/// of WARP hold no card.
#[test]
fn only_a_software_adapter_is_taken_for_warp() {
    for backend_type in [GraphicsBackendType::Dx12, GraphicsBackendType::Vulkan] {
        let software = adapter(backend_type, RendererDeviceType::Cpu);
        let wrong = wrong_adapter(OffscreenAdapter::Software, &software);
        assert_eq!(wrong, None, "{software:?}");

        for device_type in [
            RendererDeviceType::DiscreteGpu,
            RendererDeviceType::IntegratedGpu,
            RendererDeviceType::VirtualGpu,
            RendererDeviceType::Unknown,
        ] {
            let got = adapter(backend_type, device_type);
            assert_is_the_wrong_adapter(OffscreenAdapter::Software, &got, &["WARP"]);
        }
    }
}
