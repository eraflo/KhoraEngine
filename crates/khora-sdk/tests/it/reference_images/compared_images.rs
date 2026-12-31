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

//! What the comparison of an image with its reference finds, says and writes.

use super::comparison::{compare, Bars, Difference};
use super::drawn_image::{Image, SIZE};
use image::RgbaImage;
use khora_sdk::prelude::AssetUUID;
use std::path::{Path, PathBuf};

/// How many pixels an image has.
const PIXELS: usize = (SIZE.width * SIZE.height) as usize;

/// How many red, green and blue values an image has: what a mean is taken over.
const COLOUR_VALUES: usize = PIXELS * 3;

/// The most that all the colour values of an image may differ by in total: a mean of 0.1.
const MOST_IN_TOTAL: usize = COLOUR_VALUES / 10;

const BLACK: [u8; 4] = [0, 0, 0, 255];
const GREY: [u8; 4] = [100, 100, 100, 255];

/// The command that accepts the image compared by a [`Bench`].
const ACCEPT: &str = "cargo xtask accept-render two_lamps";

/// A folder of its own for one comparison, removed when dropped.
struct Bench {
    root: PathBuf,
    reference: PathBuf,
    out: PathBuf,
}

impl Bench {
    /// Makes a folder that holds no reference, and where nothing was compared.
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "khora-sdk-compared-images-{}-{}",
            std::process::id(),
            AssetUUID::new()
        ));
        std::fs::create_dir_all(&root).expect("a temporary folder");
        Self {
            reference: root.join("two_lamps.png"),
            out: root.join("render").join("drawn"),
            root,
        }
    }

    /// Makes a folder whose reference is `expected`.
    fn with_reference(expected: &Image) -> Self {
        let bench = Self::new();
        expected.save(&bench.reference);
        bench
    }

    /// Makes a folder whose reference file holds `bytes`.
    fn with_reference_file(bytes: &[u8]) -> Self {
        let bench = Self::new();
        std::fs::write(&bench.reference, bytes).expect("the reference is written");
        bench
    }

    /// Leaves in the output folder the images of an earlier failure.
    fn fail_earlier(&self) {
        std::fs::create_dir_all(&self.out).expect("the output folder is made");
        filled([9, 9, 9, 255]).save(&self.got_png());
        std::fs::write(self.compare_png(), b"an earlier failure").expect("a file is written");
    }

    fn compare(&self, got: &Image) -> Result<(), String> {
        compare(&self.reference, got, &self.out)
    }

    /// Compares `got` and returns the error's text.
    fn refusal(&self, got: &Image) -> String {
        self.compare(got).expect_err("the image is refused")
    }

    fn got_png(&self) -> PathBuf {
        self.out.join("got.png")
    }

    fn compare_png(&self) -> PathBuf {
        self.out.join("compare.png")
    }

    /// Returns `message` without this folder's paths, whose digits are not the message's.
    fn without_paths(&self, message: &str) -> String {
        message.replace(&self.root.display().to_string(), "")
    }

    fn assert_got_png_holds(&self, got: &Image) {
        let kept = Image::open(&self.got_png()).expect("got.png reads");
        assert!(kept == *got, "got.png is not the image drawn");
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Returns an image of one colour.
fn filled(colour: [u8; 4]) -> Image {
    Image::new(colour.repeat(PIXELS))
}

/// Returns `image` with each of its first `count` pixels changed by `change`.
fn with_first_pixels(image: &Image, count: usize, change: impl Fn(&mut [u8; 4])) -> Image {
    let mut rgba = image.rgba().to_vec();
    for pixel in &mut rgba.as_chunks_mut::<4>().0[..count] {
        change(pixel);
    }
    Image::new(rgba)
}

/// Returns `image` with the pixel at `x`, `y` set to `colour`.
fn with_pixel(image: &Image, (x, y): (u32, u32), colour: [u8; 4]) -> Image {
    let mut rgba = image.rgba().to_vec();
    rgba.as_chunks_mut::<4>().0[(y * SIZE.width + x) as usize] = colour;
    Image::new(rgba)
}

/// Returns an opaque image where no two pixels have the same colour.
fn all_different() -> Image {
    let rgba = (0..SIZE.height)
        .flat_map(|y| {
            (0..SIZE.width).flat_map(move |x| [(x % 256) as u8, y as u8, (x / 2) as u8, 255])
        })
        .collect();
    Image::new(rgba)
}

/// Returns the third of `picture` that starts at the column `left`.
fn third(picture: &RgbaImage, left: u32) -> RgbaImage {
    image::imageops::crop_imm(picture, left, 0, SIZE.width, SIZE.height).to_image()
}

/// Reads `compare.png` and returns its three parts: expected, got, difference.
fn parts_of(compare_png: &Path) -> [RgbaImage; 3] {
    let picture = image::open(compare_png)
        .expect("compare.png reads")
        .into_rgba8();
    assert_eq!(picture.dimensions(), (960, 180));
    [
        third(&picture, 0),
        third(&picture, 320),
        third(&picture, 640),
    ]
}

fn assert_mean(difference: Difference, total: usize) {
    let mean = total as f64 / COLOUR_VALUES as f64;
    assert!(
        (difference.mean - mean).abs() < 1e-12,
        "a mean of {}, not {mean}",
        difference.mean
    );
}

#[test]
fn an_image_does_not_differ_from_itself() {
    let difference = Bars::ON_WARP.measure(&all_different(), &all_different());
    assert_eq!(
        difference,
        Difference {
            mean: 0.0,
            pixels: 0
        }
    );
}

#[test]
fn the_mean_is_over_the_colour_values_of_the_whole_image() {
    let got = with_pixel(&filled(GREY), (5, 7), [103, 106, 109, 255]);
    assert_mean(Bars::ON_WARP.measure(&filled(GREY), &got), 3 + 6 + 9);
}

#[test]
fn a_brighter_and_a_darker_pixel_do_not_make_up_for_each_other() {
    let brighter = with_pixel(&filled(GREY), (0, 0), [110, 100, 100, 255]);
    let got = with_pixel(&brighter, (1, 0), [90, 100, 100, 255]);
    let difference = Bars::ON_WARP.measure(&filled(GREY), &got);
    assert_mean(difference, 20);
    assert_eq!(difference.pixels, 2);
}

#[test]
fn black_and_white_are_as_far_as_two_images_can_be_either_way() {
    let farthest = Difference {
        mean: 255.0,
        pixels: PIXELS,
    };
    let white = filled([255; 4]);
    assert_eq!(Bars::ON_WARP.measure(&filled(BLACK), &white), farthest);
    assert_eq!(Bars::ON_WARP.measure(&white, &filled(BLACK)), farthest);
}

#[test]
fn a_pixel_counts_when_any_channel_is_more_than_one_away() {
    let grey = filled([100; 4]);
    for channel in 0..4 {
        for (value, counted) in [(98, 1), (99, 0), (101, 0), (102, 1)] {
            let mut colour = [100; 4];
            colour[channel] = value;
            let got = with_pixel(&grey, (319, 179), colour);
            assert_eq!(
                Bars::ON_WARP.measure(&grey, &got).pixels,
                counted,
                "channel {channel} at {value}"
            );
        }
    }
}

#[test]
fn a_pixel_one_away_on_every_channel_is_not_counted() {
    let difference = Bars::ON_WARP.measure(&filled([100; 4]), &filled([101; 4]));
    assert_eq!(difference.pixels, 0);
    assert_mean(difference, COLOUR_VALUES);
}

#[test]
fn a_pixel_far_on_every_channel_is_counted_once() {
    let got = with_pixel(&filled([100; 4]), (160, 90), [0, 255, 0, 255]);
    assert_eq!(Bars::ON_WARP.measure(&filled([100; 4]), &got).pixels, 1);
}

#[test]
fn alpha_counts_in_the_pixels_and_not_in_the_mean() {
    let got = with_pixel(&filled(GREY), (3, 3), [100, 100, 100, 0]);
    assert_eq!(
        Bars::ON_WARP.measure(&filled(GREY), &got),
        Difference {
            mean: 0.0,
            pixels: 1
        }
    );
}

#[test]
fn the_same_picture_is_within_each_bar_up_to_the_bar_itself() {
    for (mean, pixels, within) in [
        (0.0, 0, true),
        (0.1, 0, true),
        (0.0, 57, true),
        (0.1, 57, true),
        (0.100_001, 0, false),
        (0.0, 58, false),
        (0.100_001, 57, false),
        (0.1, 58, false),
        (255.0, PIXELS, false),
    ] {
        let difference = Difference { mean, pixels };
        assert_eq!(Bars::ON_WARP.allow(difference), within, "{difference:?}");
    }
}

#[test]
fn an_image_equal_to_its_reference_passes_and_is_kept() {
    let bench = Bench::with_reference(&all_different());
    assert_eq!(bench.compare(&all_different()), Ok(()));
    bench.assert_got_png_holds(&all_different());
    assert!(!bench.compare_png().exists());
}

#[test]
fn fifty_seven_pixels_apart_pass_and_one_more_fails() {
    let bench = Bench::with_reference(&filled(GREY));
    let two_apart = |count| with_first_pixels(&filled(GREY), count, |pixel| pixel[1] += 2);
    assert_eq!(bench.compare(&two_apart(57)), Ok(()));
    bench.refusal(&two_apart(58));
}

#[test]
fn a_mean_of_a_tenth_passes_and_one_value_more_fails() {
    let bench = Bench::with_reference(&filled(GREY));
    let one_apart = |count| with_first_pixels(&filled(GREY), count, |pixel| pixel[2] -= 1);
    assert_eq!(bench.compare(&one_apart(MOST_IN_TOTAL)), Ok(()));
    bench.refusal(&one_apart(MOST_IN_TOTAL + 1));
}

#[test]
fn an_image_that_passes_replaces_the_images_of_an_earlier_failure() {
    let bench = Bench::with_reference(&filled(GREY));
    bench.fail_earlier();
    let got = with_pixel(&filled(GREY), (8, 8), [90, 100, 100, 255]);
    assert_eq!(bench.compare(&got), Ok(()));
    bench.assert_got_png_holds(&got);
    assert!(!bench.compare_png().exists());
}

#[test]
fn an_image_that_fails_replaces_the_images_of_an_earlier_failure() {
    let bench = Bench::with_reference(&filled(GREY));
    bench.fail_earlier();
    bench.refusal(&filled(BLACK));
    bench.assert_got_png_holds(&filled(BLACK));
    let [_, got, _] = parts_of(&bench.compare_png());
    assert!(got.as_raw() == filled(BLACK).rgba());
}

#[test]
fn a_failure_shows_the_expected_image_the_one_drawn_and_their_difference() {
    let changes = [
        ((0, 0), [0, 0, 0, 255], [3, 1, 0, 255], [48, 16, 0, 255]),
        (
            (319, 0),
            [90, 90, 90, 255],
            [75, 74, 73, 255],
            [240, 255, 255, 255],
        ),
        (
            (0, 179),
            [50, 50, 50, 255],
            [65, 66, 67, 255],
            [240, 255, 255, 255],
        ),
        (
            (319, 179),
            [0, 255, 0, 255],
            [255, 0, 0, 255],
            [255, 255, 0, 255],
        ),
        (
            (200, 60),
            [7, 7, 200, 255],
            [7, 7, 195, 255],
            [0, 0, 80, 255],
        ),
    ];
    let mut expected = all_different();
    let mut got = all_different();
    // Enough of the picture is changed to be over a bar whatever the pixels above are.
    let mut shown = RgbaImage::from_pixel(SIZE.width, SIZE.height, image::Rgba(BLACK));
    for x in 0..SIZE.width {
        expected = with_pixel(&expected, (x, 90), [20, 30, 40, 255]);
        got = with_pixel(&got, (x, 90), [20, 26, 40, 255]);
        shown.put_pixel(x, 90, image::Rgba([0, 64, 0, 255]));
    }
    for ((x, y), before, after, difference) in changes {
        expected = with_pixel(&expected, (x, y), before);
        got = with_pixel(&got, (x, y), after);
        shown.put_pixel(x, y, image::Rgba(difference));
    }

    let bench = Bench::with_reference(&expected);
    bench.refusal(&got);

    bench.assert_got_png_holds(&got);
    let [left, middle, right] = parts_of(&bench.compare_png());
    assert!(left.as_raw() == expected.rgba(), "the left part");
    assert!(middle.as_raw() == got.rgba(), "the middle part");
    for (x, y, pixel) in right.enumerate_pixels() {
        assert_eq!(pixel, shown.get_pixel(x, y), "the difference at {x}, {y}");
    }
}

#[test]
fn an_image_too_transparent_fails_and_its_difference_is_opaque() {
    let bench = Bench::with_reference(&filled(GREY));
    let got = filled([100, 100, 100, 40]);
    bench.refusal(&got);
    bench.assert_got_png_holds(&got);
    let [_, _, difference] = parts_of(&bench.compare_png());
    assert!(difference.as_raw() == filled(BLACK).rgba());
}

#[test]
fn a_failure_gives_its_numbers_the_bars_where_to_look_and_how_to_accept() {
    let bench = Bench::with_reference(&filled(GREY));
    let got = with_first_pixels(&filled(GREY), 864, |pixel| pixel[0] += 50);
    let message = bench.refusal(&got);
    let path = bench.compare_png().display().to_string();
    assert!(message.contains(&path), "no {path} in: {message}");
    let said = bench.without_paths(&message);
    for fact in ["0.25", "0.1", "864", "57", ACCEPT] {
        assert!(said.contains(fact), "no {fact} in: {message}");
    }
}

#[test]
fn the_scene_to_accept_is_named_as_its_reference_file_without_its_extension() {
    let bench = Bench::with_reference(&filled(GREY));
    let message = bench.refusal(&filled(BLACK));
    let (_, scene) = message
        .split_once("cargo xtask accept-render ")
        .expect("the command");
    let ends_there = scene
        .strip_prefix("two_lamps")
        .is_some_and(|rest| !rest.starts_with(|c: char| c == '_' || c.is_alphanumeric()));
    assert!(ends_there && !scene.contains("two_lamps.png"), "{message}");
}

#[test]
fn without_a_reference_the_image_is_kept_and_refused() {
    let bench = Bench::new();
    bench.fail_earlier();
    let message = bench.refusal(&all_different());
    bench.assert_got_png_holds(&all_different());
    assert!(!bench.compare_png().exists());
    assert!(!bench.reference.exists(), "a reference was written");
    let path = bench.got_png().display().to_string();
    assert!(message.contains(&path), "no {path} in: {message}");
    let said = bench.without_paths(&message).to_lowercase();
    for fact in ["reference", ACCEPT] {
        assert!(said.contains(fact), "no {fact} in: {message}");
    }
}

#[test]
fn a_reference_that_is_not_a_readable_png_is_refused_and_left_alone() {
    let bench = Bench::with_reference(&all_different());
    let whole = std::fs::read(&bench.reference).expect("the reference reads");
    for bytes in [
        &b""[..],
        b"not an image",
        &whole[..8],
        &whole[..whole.len() / 2],
    ] {
        let bench = Bench::with_reference_file(bytes);
        bench.fail_earlier();
        let message = bench.refusal(&all_different());
        bench.assert_got_png_holds(&all_different());
        assert!(!bench.compare_png().exists());
        let path = bench.reference.display().to_string();
        assert!(message.contains(&path), "no {path} in: {message}");
        assert!(message.contains(ACCEPT), "{message}");
        let kept = std::fs::read(&bench.reference).expect("the reference reads");
        assert!(kept == bytes, "the reference was written");
    }
}

#[test]
fn a_reference_of_another_size_is_refused_with_its_size_and_left_alone() {
    // The second has as many pixels as a scene's image.
    for (width, height) in [(640, 360), (180, 320), (1, 1)] {
        let bench = Bench::new();
        RgbaImage::from_pixel(width, height, image::Rgba(GREY))
            .save(&bench.reference)
            .expect("the reference is written");
        let before = std::fs::read(&bench.reference).expect("the reference reads");
        bench.fail_earlier();
        let message = bench.refusal(&filled(GREY));
        bench.assert_got_png_holds(&filled(GREY));
        assert!(!bench.compare_png().exists());
        let said = bench.without_paths(&message);
        for fact in [&format!("{width} x {height}"), "320 x 180", ACCEPT] {
            assert!(said.contains(fact), "no {fact} in: {message}");
        }
        let after = std::fs::read(&bench.reference).expect("the reference reads");
        assert!(after == before, "the reference was written");
    }
}

#[test]
fn the_reference_file_is_never_written_whether_the_image_passes_or_not() {
    let bench = Bench::with_reference(&filled(GREY));
    let before = std::fs::read(&bench.reference).expect("the reference reads");
    let close = with_pixel(&filled(GREY), (0, 0), [120, 100, 100, 255]);
    assert_eq!(bench.compare(&close), Ok(()));
    bench.refusal(&filled(BLACK));
    let after = std::fs::read(&bench.reference).expect("the reference reads");
    assert!(after == before);
}
