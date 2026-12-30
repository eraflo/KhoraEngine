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

//! What a scene looks like, in memory and as a PNG file.

use khora_sdk::khora_core::math::Extent2D;
use std::path::Path;

/// The size every scene is drawn at.
pub const SIZE: Extent2D = Extent2D {
    width: 320,
    height: 180,
};

/// An image of [`SIZE`]: RGBA8 sRGB rows from the top.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    rgba: Vec<u8>,
}

impl Image {
    /// Returns the image of these bytes.
    ///
    /// # Panics
    ///
    /// Panics unless they are the pixels of an image of [`SIZE`].
    pub fn new(rgba: Vec<u8>) -> Self {
        assert_eq!(
            rgba.len(),
            (SIZE.width * SIZE.height * 4) as usize,
            "the bytes of an image of {SIZE:?}"
        );
        Self { rgba }
    }

    /// Reads the image of the PNG file `path`.
    ///
    /// # Errors
    ///
    /// Says why when the file cannot be read as an image, or has another size.
    pub fn open(path: &Path) -> Result<Self, String> {
        let read = image::open(path)
            .map_err(|error| format!("{} cannot be read: {error}", path.display()))?
            .into_rgba8();
        if read.dimensions() != (SIZE.width, SIZE.height) {
            return Err(format!(
                "{} is {} x {}, not {} x {}",
                path.display(),
                read.width(),
                read.height(),
                SIZE.width,
                SIZE.height
            ));
        }
        Ok(Self::new(read.into_raw()))
    }

    /// Returns the image's bytes.
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// Writes the image as the PNG file `path`, over a former one.
    pub fn save(&self, path: &Path) {
        image::save_buffer(
            path,
            &self.rgba,
            SIZE.width,
            SIZE.height,
            image::ColorType::Rgba8,
        )
        .unwrap_or_else(|error| panic!("{} cannot be written: {error}", path.display()));
    }
}
