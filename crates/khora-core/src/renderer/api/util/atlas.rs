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

//! Centralized texture atlas utility for UI and Text rendering.

use crate::math::{Extent3D, Origin3D, Vec2};
use crate::renderer::api::resource::{
    ImageAspect, TextureDescriptor, TextureDimension, TextureId, TextureUsage,
    TextureViewDescriptor, TextureViewId,
};
use crate::renderer::api::resource::{SampleCount, TextureFormat};
use crate::renderer::GraphicsDevice;
use std::borrow::Cow;

/// A rect within a texture atlas (UV coordinates).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AtlasRect {
    /// Minimum UV coordinates (top-left).
    pub min: crate::math::Vec2,
    /// Maximum UV coordinates (bottom-right).
    pub max: crate::math::Vec2,
}

impl crate::asset::Stored for AtlasRect {}

/// A dynamic texture atlas that manages allocation and GPU updates.
pub struct TextureAtlas {
    texture: TextureId,
    view: TextureViewId,
    size: u32,
    cursor_x: u32,
    cursor_y: u32,
    row_height: u32,
    padding: u32,
}

impl TextureAtlas {
    /// Creates a new texture atlas with the specified size, cleared.
    ///
    /// Its texture can be copied from, so what it holds can be carried to
    /// another atlas by the device.
    ///
    /// # Errors
    ///
    /// Fails when the device cannot create the atlas texture, its view, or
    /// clear it; what was made is given back.
    pub fn new(
        device: &dyn GraphicsDevice,
        size: u32,
        format: TextureFormat,
        label: &str,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let texture = device.create_texture(&TextureDescriptor {
            label: Some(Cow::Borrowed(label)),
            size: Extent3D {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: SampleCount::X1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsage::TEXTURE_BINDING | TextureUsage::COPY_DST | TextureUsage::COPY_SRC,
            view_formats: Cow::Borrowed(&[]),
        })?;

        let view = match device.create_texture_view(
            texture,
            &TextureViewDescriptor {
                label: Some(Cow::Owned(format!("{}_view", label))),
                format: None,
                dimension: None,
                aspect: ImageAspect::All,
                base_mip_level: 0,
                mip_level_count: None,
                base_array_layer: 0,
                array_layer_count: None,
            },
        ) {
            Ok(view) => view,
            Err(error) => {
                give_back(device, None, texture);
                return Err(error.into());
            }
        };
        // Initialize with black/transparent
        let clear_data = vec![0u8; (size * size * format.bytes_per_pixel()) as usize];
        if let Err(error) = device.write_texture(
            texture,
            &clear_data,
            Some(format.bytes_per_pixel() * size),
            Origin3D::default(),
            Extent3D {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
        ) {
            give_back(device, Some(view), texture);
            return Err(error.into());
        }

        Ok(Self {
            texture,
            view,
            size,
            cursor_x: 2,
            cursor_y: 2,
            row_height: 0,
            padding: 2,
        })
    }

    /// Allocates space for a sub-texture and uploads data to the GPU.
    pub fn allocate_and_upload(
        &mut self,
        device: &dyn GraphicsDevice,
        width: u32,
        height: u32,
        pixels: &[u8],
        bytes_per_pixel: u32,
    ) -> Option<AtlasRect> {
        // Where the image would go, worked out before anything moves: a
        // refused image leaves the atlas exactly as it was.
        let (ax, ay, row_height) = self.placement(width, height)?;
        device
            .write_texture(
                self.texture,
                pixels,
                Some(width * bytes_per_pixel),
                Origin3D { x: ax, y: ay, z: 0 },
                Extent3D {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            )
            .ok()?;

        Some(self.take(ax, ay, row_height, width, height))
    }

    /// Allocates space for a sub-texture without filling it, for a copy the
    /// device makes into it; `None` when it does not fit.
    pub fn allocate(&mut self, width: u32, height: u32) -> Option<AtlasRect> {
        let (ax, ay, row_height) = self.placement(width, height)?;
        Some(self.take(ax, ay, row_height, width, height))
    }

    /// Returns where `rect` starts in the texture, in texels.
    pub fn origin_of(&self, rect: &AtlasRect) -> Origin3D {
        Origin3D {
            x: (rect.min.x * self.size as f32).round() as u32,
            y: (rect.min.y * self.size as f32).round() as u32,
            z: 0,
        }
    }

    /// Returns the size of `rect`, in texels.
    pub fn extent_of(&self, rect: &AtlasRect) -> Extent3D {
        let size = self.size as f32;
        Extent3D {
            width: ((rect.max.x - rect.min.x) * size).round() as u32,
            height: ((rect.max.y - rect.min.y) * size).round() as u32,
            depth_or_array_layers: 1,
        }
    }

    /// Returns where a `width` × `height` sub-texture would go, and the row
    /// height after it; `None` when it does not fit.
    fn placement(&self, width: u32, height: u32) -> Option<(u32, u32, u32)> {
        let (ax, ay, row_height) = if self.cursor_x + width + self.padding > self.size {
            // New row
            (
                self.padding,
                self.cursor_y + self.row_height + self.padding,
                0,
            )
        } else {
            (self.cursor_x, self.cursor_y, self.row_height)
        };
        if ax + width + self.padding > self.size || ay + height + self.padding > self.size {
            return None;
        }
        Some((ax, ay, row_height))
    }

    /// Takes the place at `(ax, ay)` for a `width` × `height` sub-texture and returns its rect.
    fn take(&mut self, ax: u32, ay: u32, row_height: u32, width: u32, height: u32) -> AtlasRect {
        self.cursor_x = ax + width + self.padding;
        self.cursor_y = ay;
        self.row_height = row_height.max(height);
        AtlasRect {
            min: Vec2::new(ax as f32 / self.size as f32, ay as f32 / self.size as f32),
            max: Vec2::new(
                (ax + width) as f32 / self.size as f32,
                (ay + height) as f32 / self.size as f32,
            ),
        }
    }

    /// Returns whether an image `width` × `height` fits this atlas once empty: a
    /// `false` means no rebuild will ever make room for it.
    pub fn could_hold(&self, width: u32, height: u32) -> bool {
        fits_when_empty(self.size, self.padding, width, height)
    }

    /// Returns the texture handle that stores the atlas pixels.
    pub fn texture(&self) -> TextureId {
        self.texture
    }

    /// Returns the texture view used to sample the atlas.
    pub fn view(&self) -> TextureViewId {
        self.view
    }

    /// Returns the atlas side length in pixels.
    pub fn size(&self) -> u32 {
        self.size
    }
}

/// Gives back what a refused [`TextureAtlas::new`] made, logging what the device refuses.
fn give_back(device: &dyn GraphicsDevice, view: Option<TextureViewId>, texture: TextureId) {
    if let Some(view) = view {
        if let Err(error) = device.destroy_texture_view(view) {
            log::warn!("giving back an atlas view: {error}");
        }
    }
    if let Err(error) = device.destroy_texture(texture) {
        log::warn!("giving back an atlas texture: {error}");
    }
}

/// Returns whether an image fits an empty atlas of side `size` whose images keep
/// `padding` pixels from each other and from the edges.
fn fits_when_empty(size: u32, padding: u32, width: u32, height: u32) -> bool {
    let margins = padding.saturating_mul(2);
    width.saturating_add(margins) <= size && height.saturating_add(margins) <= size
}

#[cfg(test)]
mod tests {
    use super::{fits_when_empty, Extent3D, Origin3D, TextureAtlas, TextureId, TextureViewId};

    /// An atlas of side `size`, its images `padding` pixels apart, partly filled.
    fn atlas(size: u32, padding: u32) -> TextureAtlas {
        TextureAtlas {
            texture: TextureId(0),
            view: TextureViewId(0),
            size,
            cursor_x: size,
            cursor_y: size,
            row_height: size,
            padding,
        }
    }

    /// **An atlas could hold what an empty one of its size and padding fits**,
    /// however full it is now.
    #[test]
    fn an_atlas_could_hold_what_fits_it_once_empty() {
        let full = atlas(32, 2);

        assert!(full.could_hold(28, 28));
        assert!(!full.could_hold(29, 28), "no rebuild makes room for it");
    }

    /// An image fits an empty atlas when it leaves the padding on both sides,
    /// along each axis.
    #[test]
    fn an_image_fits_an_empty_atlas_within_its_padding() {
        assert!(fits_when_empty(32, 2, 28, 28));
        assert!(!fits_when_empty(32, 2, 29, 28));
        assert!(!fits_when_empty(32, 2, 28, 29));
        assert!(fits_when_empty(32, 2, 0, 0));
        assert!(
            !fits_when_empty(3, 2, 0, 0),
            "an atlas narrower than its padding holds nothing"
        );
    }

    /// An empty atlas of side `size`, its images 2 pixels apart, as `new` starts one.
    fn empty(size: u32) -> TextureAtlas {
        TextureAtlas {
            cursor_x: 2,
            cursor_y: 2,
            row_height: 0,
            ..atlas(size, 2)
        }
    }

    /// **Allocating takes the next place without filling it**, row after row,
    /// and refuses what does not fit the room left.
    #[test]
    fn allocate_takes_the_next_place_and_refuses_past_the_last() {
        let mut page = empty(64);

        let first = page.allocate(28, 28).expect("the first place");
        let second = page.allocate(28, 28).expect("beside it");
        let third = page.allocate(28, 28).expect("on the next row");

        assert_eq!(page.origin_of(&first), Origin3D { x: 2, y: 2, z: 0 });
        assert_eq!(page.origin_of(&second), Origin3D { x: 32, y: 2, z: 0 });
        assert_eq!(page.origin_of(&third), Origin3D { x: 2, y: 32, z: 0 });
        assert!(page.allocate(28, 28).is_some(), "the last place");
        assert!(page.allocate(28, 28).is_none(), "the page is full");
    }

    /// **A rect's origin and extent are its place in texels**, as allocated.
    #[test]
    fn origin_of_and_extent_of_give_a_rect_back_in_texels() {
        let mut page = empty(2048);

        let rect = page.allocate(300, 17).expect("a place");

        assert_eq!(page.origin_of(&rect), Origin3D { x: 2, y: 2, z: 0 });
        assert_eq!(
            page.extent_of(&rect),
            Extent3D {
                width: 300,
                height: 17,
                depth_or_array_layers: 1,
            }
        );
    }
}
