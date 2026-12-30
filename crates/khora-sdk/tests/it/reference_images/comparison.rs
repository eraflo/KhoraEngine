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

//! How far a drawn image is from its reference, and what a person looks at when it is too far.

use super::drawn_image::{Image, SIZE};
use std::path::Path;

/// The mean difference up to which two images are the same picture, out of 255.
const MEAN_BAR: f64 = 0.1;

/// How many pixels may be more than 1 away in the same picture: 0.1 % of them.
const PIXELS_BAR: usize = 57;

/// How many times the difference shown to a person is the real one.
const SHOWN_TIMES: u8 = 16;

/// How far an image is from its reference.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Difference {
    /// The mean difference of the red, green and blue values, out of 255.
    pub mean: f64,
    /// How many pixels have a channel, alpha included, more than 1 away.
    pub pixels: usize,
}

impl Difference {
    /// Measures how far `got` is from `expected`.
    pub fn between(expected: &Image, got: &Image) -> Self {
        let mut total = 0_u32;
        let mut pixels = 0;
        for [red, green, blue, alpha] in differences(expected, got) {
            total += u32::from(red) + u32::from(green) + u32::from(blue);
            pixels += usize::from([red, green, blue, alpha].into_iter().any(|far| far > 1));
        }
        let values = SIZE.width * SIZE.height * 3;
        Self {
            mean: f64::from(total) / f64::from(values),
            pixels,
        }
    }

    /// Returns whether it is small enough for the two images to be the same picture.
    pub fn is_within_bars(&self) -> bool {
        self.mean <= MEAN_BAR && self.pixels <= PIXELS_BAR
    }
}

/// Compares `got` with its own reference image, as [`compare_with`] does.
///
/// # Errors
///
/// What [`compare_with`] says, and the command that accepts the image.
pub fn compare(reference: &Path, got: &Image, out: &Path) -> Result<(), String> {
    compare_with(reference, got, out).map_err(|why| {
        let scene = reference.file_stem().unwrap_or_default().display();
        format!(
            "{why}\nIf this is the picture wanted, once a person has looked at it: \
             cargo xtask accept-render {scene}"
        )
    })
}

/// Compares `got` with the image kept at `reference`, and writes into `out` what a person needs to judge.
///
/// `out/got.png` is always written; `out/compare.png` (expected, got,
/// difference) only when they differ. The reference is never written.
///
/// # Errors
///
/// Says what differs, or why there is nothing to compare with.
pub fn compare_with(reference: &Path, got: &Image, out: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out).expect("the folder of the images is made");
    let got_path = out.join("got.png");
    got.save(&got_path);
    let sheet_path = out.join("compare.png");
    if sheet_path.exists() {
        std::fs::remove_file(&sheet_path).expect("the former comparison is removed");
    }

    let scene = reference.file_stem().unwrap_or_default().display();
    if !reference.exists() {
        return Err(format!(
            "`{scene}` has no reference image. It was drawn as {}",
            got_path.display()
        ));
    }
    let expected = Image::open(reference).map_err(|why| {
        format!(
            "the reference image {why}\nThe scene was drawn as {}",
            got_path.display()
        )
    })?;
    let difference = Difference::between(&expected, got);
    if difference.is_within_bars() {
        return Ok(());
    }
    save_sheet(&expected, got, &sheet_path);
    Err(format!(
        "`{scene}` is not drawn as in its reference image: mean difference {:.4} (at most {MEAN_BAR}), \
         {} pixels more than 1 away (at most {PIXELS_BAR})\n\
         Expected, drawn, difference x{SHOWN_TIMES}: {}",
        difference.mean,
        difference.pixels,
        sheet_path.display()
    ))
}

/// Returns how far apart the channels of each pixel are.
fn differences<'a>(expected: &'a Image, got: &'a Image) -> impl Iterator<Item = [u8; 4]> + 'a {
    let pixels = |image: &'a Image| image.rgba().as_chunks::<4>().0.iter();
    pixels(expected)
        .zip(pixels(got))
        .map(|(a, b)| std::array::from_fn(|channel| a[channel].abs_diff(b[channel])))
}

/// Writes at `path` the two images and their difference, side by side.
fn save_sheet(expected: &Image, got: &Image, path: &Path) {
    let shown: Vec<u8> = differences(expected, got)
        .flat_map(|[red, green, blue, _]| {
            let [red, green, blue] = [red, green, blue].map(|far| far.saturating_mul(SHOWN_TIMES));
            [red, green, blue, 255]
        })
        .collect();
    let row = (SIZE.width * 4) as usize;
    let rows = (expected.rgba().chunks_exact(row))
        .zip(got.rgba().chunks_exact(row))
        .zip(shown.chunks_exact(row));
    let sheet: Vec<u8> = rows
        .flat_map(|((expected, got), shown)| [expected, got, shown].concat())
        .collect();
    image::save_buffer(
        path,
        &sheet,
        SIZE.width * 3,
        SIZE.height,
        image::ColorType::Rgba8,
    )
    .expect("the comparison is written");
}
