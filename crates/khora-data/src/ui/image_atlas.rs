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

//! [`UiImageAtlas`]: the UI images' GPU atlas, a live page and the pages retired from it.
//!
//! A runtime resource the `image_on_gpu` residency fills before the agents run.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use khora_core::renderer::api::resource::{CpuTexture, TextureFormat};
use khora_core::renderer::api::util::TextureAtlas;
use khora_core::renderer::GraphicsDevice;
use khora_core::residency::ResidencyError;
use khora_core::sync::LockExt;

use crate::residency::{ImageOnGpu, UiImageRect};
use khora_core::residency::Residency;

/// The side of the atlas [`UiImageAtlas::new`] makes, in pixels.
const DEFAULT_SIZE: u32 = 2048;

/// The label of an atlas page's texture.
const LABEL: &str = "ui_image_atlas";

/// The UI images' GPU atlas: the live page images are placed on and sampled
/// from, and the pages retired from it while a rect still stands on them.
///
/// A runtime resource. The `image_on_gpu` residency makes the pages and fills
/// them; the UI lane binds the live page through [`lock_atlas`](Self::lock_atlas)
/// and reads each image's rect from the asset store. A page packs rects one
/// after the other and frees none alone: a rect released is room lost. When
/// an image finds no room on a page holding some, a fresh page is started and
/// the rects still wanted are carried onto it; the old page is destroyed when
/// its last rect is released.
///
/// # Locks
///
/// The live page's `Mutex` sits above the device's leaf lock: it is held
/// across the device calls that make, fill, copy or destroy pages, never
/// across a call that calls back. The book of pages sits between the two: taken
/// after the live page, held across a carry's device copy, and never taken by
/// the device. The order only descends: live page, book, device.
pub struct UiImageAtlas {
    /// The side of a page, in pixels.
    size: u32,
    /// The live page, made on the first image placed once a graphics device
    /// is available.
    atlas: Mutex<Option<TextureAtlas>>,
    /// The live page's number and rects, and the pages retired from it.
    book: Mutex<PageBook>,
}

impl UiImageAtlas {
    /// Creates an empty resource whose pages, once made, are 2048 pixels
    /// square.
    #[must_use]
    pub fn new() -> Self {
        Self::with_size(DEFAULT_SIZE)
    }

    /// Creates an empty resource whose pages, once made, are `size` pixels
    /// square.
    #[must_use]
    pub fn with_size(size: u32) -> Self {
        Self {
            size,
            atlas: Mutex::new(None),
            book: Mutex::new(PageBook::default()),
        }
    }

    /// Makes the live page if it is not made yet; idempotent.
    ///
    /// Returns whether the page exists after the call.
    pub fn ensure_atlas(&self, device: &dyn GraphicsDevice) -> bool {
        let Some(mut guard) = self.lock_atlas() else {
            return false;
        };
        self.made(&mut guard, device).is_some()
    }

    /// Locks the live page, for the UI lane's read of its view.
    ///
    /// `None` when the lock is poisoned. Hold the guard no longer than the
    /// work needs.
    pub fn lock_atlas(&self) -> Option<MutexGuard<'_, Option<TextureAtlas>>> {
        match self.atlas.lock() {
            Ok(g) => Some(g),
            Err(e) => {
                log::error!("UiImageAtlas: mutex poisoned: {}", e);
                None
            }
        }
    }

    /// Reports whether the live page has been made.
    pub fn has_atlas(&self) -> bool {
        self.atlas.lock().ok().is_some_and(|g| g.is_some())
    }

    /// Returns the number of the live page, once made: a rect on another page is not drawn from it.
    pub fn live_page(&self) -> Option<u32> {
        self.has_atlas().then(|| self.book.lock_recovered().live)
    }

    /// Places `source` on the live page, making the page if it is not yet.
    ///
    /// # Errors
    ///
    /// Refused when no page could ever hold it, or the page cannot be made;
    /// short of room (`no_room`) when the live page is full.
    pub(crate) fn place(
        &self,
        device: &dyn GraphicsDevice,
        source: &CpuTexture,
    ) -> Result<UiImageRect, ResidencyError> {
        let (width, height) = (source.size.width, source.size.height);
        let mut guard = self
            .lock_atlas()
            .ok_or_else(|| refused("its lock is poisoned"))?;
        let atlas = self
            .made(&mut guard, device)
            .ok_or_else(|| refused("its page cannot be made"))?;
        if !atlas.could_hold(width, height) {
            return Err(refused(format!(
                "a {width}×{height} image is larger than a page of the UI atlas"
            )));
        }
        let rect = atlas
            .allocate_and_upload(
                device,
                width,
                height,
                &source.pixels,
                source.format.bytes_per_pixel(),
            )
            .ok_or_else(|| {
                ResidencyError::no_room(
                    ImageOnGpu::NAME,
                    format!("a {width}×{height} image does not fit in the UI atlas"),
                )
            })?;
        let mut book = self.book.lock_recovered();
        book.held += 1;
        Ok(UiImageRect {
            rect,
            page: book.live,
        })
    }

    /// Copies `copy` from the retired page it stands on onto the live page, on the device.
    ///
    /// # Errors
    ///
    /// Short of room (`no_room`) when the live page is full; refused when its
    /// page is not a retired one, or the device refuses the copy.
    pub(crate) fn carry(
        &self,
        device: &dyn GraphicsDevice,
        copy: &UiImageRect,
    ) -> Result<UiImageRect, ResidencyError> {
        let mut guard = self
            .lock_atlas()
            .ok_or_else(|| refused("its lock is poisoned"))?;
        let atlas = guard
            .as_mut()
            .ok_or_else(|| refused("it has no live page"))?;
        let mut book = self.book.lock_recovered();
        let live = book.live;
        let Some(from) = book.retired.get(&copy.page) else {
            return Err(refused(format!(
                "page {} is not a retired page of the UI atlas",
                copy.page
            )));
        };
        let (origin, extent) = (
            from.atlas.origin_of(&copy.rect),
            from.atlas.extent_of(&copy.rect),
        );
        let source = from.atlas.texture();
        let rect = atlas.allocate(extent.width, extent.height).ok_or_else(|| {
            ResidencyError::no_room(
                ImageOnGpu::NAME,
                format!(
                    "a {}×{} image carried does not fit in the UI atlas",
                    extent.width, extent.height
                ),
            )
        })?;
        let mut encoder = device.create_command_encoder(Some("ui atlas carry"));
        encoder.copy_texture_to_texture(
            source,
            origin,
            atlas.texture(),
            atlas.origin_of(&rect),
            extent,
        );
        let Some(commands) = encoder.finish() else {
            // The place is taken and holds nothing: room lost.
            book.lost += 1;
            return Err(refused("the device refused the copy"));
        };
        device.submit_command_buffer(commands);
        book.held += 1;
        Ok(UiImageRect { rect, page: live })
    }

    /// Records that `copy` is not drawn any more.
    ///
    /// On the live page its rect is room lost; on a retired page, the last
    /// rect released destroys the page and its view.
    pub(crate) fn release(&self, device: &dyn GraphicsDevice, copy: &UiImageRect) {
        let emptied = {
            let mut book = self.book.lock_recovered();
            if copy.page == book.live {
                book.held = book.held.saturating_sub(1);
                book.lost += 1;
                None
            } else {
                let empty = book.retired.get_mut(&copy.page).is_some_and(|page| {
                    page.held = page.held.saturating_sub(1);
                    page.held == 0
                });
                empty.then(|| book.retired.remove(&copy.page)).flatten()
            }
        };
        if let Some(page) = emptied {
            destroy(device, &page.atlas);
        }
    }

    /// Starts a fresh live page when the live one holds room lost to released
    /// rects, retiring the old one while a rect stands on it.
    ///
    /// Returns whether a fresh page was started: `false` when the live page
    /// lost no room (a fresh one would give none), or cannot be replaced.
    pub(crate) fn reclaim(&self, device: &dyn GraphicsDevice) -> bool {
        let Some(mut guard) = self.lock_atlas() else {
            return false;
        };
        if guard.is_none() || self.book.lock_recovered().lost == 0 {
            return false;
        }
        let fresh = match TextureAtlas::new(device, self.size, TextureFormat::Rgba8Unorm, LABEL) {
            Ok(fresh) => fresh,
            Err(error) => {
                log::error!("UiImageAtlas: failed to start a fresh page: {error:?}");
                return false;
            }
        };
        let Some(old) = guard.replace(fresh) else {
            return false;
        };
        let mut book = self.book.lock_recovered();
        let (old_page, held) = (book.live, book.held);
        book.live = book.next;
        book.next += 1;
        book.held = 0;
        book.lost = 0;
        if held == 0 {
            drop(book);
            destroy(device, &old);
        } else {
            book.retired
                .insert(old_page, RetiredPage { atlas: old, held });
        }
        true
    }

    /// Returns the live page in `slot`, made on first need.
    fn made<'a>(
        &self,
        slot: &'a mut Option<TextureAtlas>,
        device: &dyn GraphicsDevice,
    ) -> Option<&'a mut TextureAtlas> {
        if slot.is_none() {
            match TextureAtlas::new(device, self.size, TextureFormat::Rgba8Unorm, LABEL) {
                Ok(atlas) => {
                    *slot = Some(atlas);
                    let mut book = self.book.lock_recovered();
                    book.live = book.next;
                    book.next += 1;
                    book.held = 0;
                    book.lost = 0;
                }
                Err(e) => {
                    log::error!("UiImageAtlas: failed to allocate GPU atlas: {:?}", e);
                    return None;
                }
            }
        }
        slot.as_mut()
    }
}

impl Default for UiImageAtlas {
    fn default() -> Self {
        Self::new()
    }
}

/// The rects of the live page and the pages retired from it.
#[derive(Default)]
struct PageBook {
    /// The number of the live page.
    live: u32,
    /// The number the next page made takes.
    next: u32,
    /// The rects held on the live page.
    held: usize,
    /// The rects released from the live page: room it cannot give again.
    lost: usize,
    /// The pages retired by a reclaim, by number, while a rect stands on them.
    retired: HashMap<u32, RetiredPage>,
}

/// A page a reclaim retired, kept while a rect stands on it.
struct RetiredPage {
    atlas: TextureAtlas,
    /// The rects still held on it.
    held: usize,
}

/// Returns a refusal of the image residency, for `reason`.
fn refused(reason: impl Into<String>) -> ResidencyError {
    ResidencyError::refused(ImageOnGpu::NAME, reason)
}

/// Destroys the texture of `atlas` and its view, logging what the device refuses.
fn destroy(device: &dyn GraphicsDevice, atlas: &TextureAtlas) {
    if let Err(error) = device.destroy_texture_view(atlas.view()) {
        log::warn!("UiImageAtlas: destroying an old page's view failed: {error}");
    }
    if let Err(error) = device.destroy_texture(atlas.texture()) {
        log::warn!("UiImageAtlas: destroying an old page failed: {error}");
    }
}

#[cfg(test)]
mod tests {
    use khora_testkit::{Ask, Event, FakeGpu, GpuKind, GpuObject, Made};

    use super::*;

    /// The size of every texture `gpu` made, in order.
    fn texture_sizes(gpu: &FakeGpu) -> Vec<(u32, u32)> {
        gpu.pick(|event| match event {
            Event::Made(Made {
                object: GpuObject::Texture { size, .. },
                ..
            }) => Some((size.width, size.height)),
            _ => None,
        })
    }

    #[test]
    fn empty_atlas_has_no_gpu_resource() {
        let atlas = UiImageAtlas::new();
        assert!(!atlas.has_atlas());
    }

    /// **The default atlas is 2048 px square.**
    #[test]
    fn the_default_atlas_is_2048_pixels_square() {
        let gpu = FakeGpu::new();
        assert!(UiImageAtlas::new().ensure_atlas(&gpu));
        assert_eq!(texture_sizes(&gpu), vec![(2048, 2048)]);
    }

    /// **An atlas made with a size is a square of that size**, made once.
    #[test]
    fn an_atlas_with_a_size_is_a_square_of_that_size() {
        let gpu = FakeGpu::new();
        let atlas = UiImageAtlas::with_size(64);
        assert!(atlas.ensure_atlas(&gpu));
        assert!(atlas.ensure_atlas(&gpu), "idempotent");
        assert_eq!(texture_sizes(&gpu), vec![(64, 64)], "made once");
    }

    /// **A page the device refuses a view for leaves no texture behind.**
    #[test]
    fn a_page_whose_view_is_refused_gives_its_texture_back() {
        let gpu = FakeGpu::new();
        gpu.refuse_when(|ask| ask.makes(&[GpuKind::TextureView]));

        assert!(!UiImageAtlas::with_size(64).ensure_atlas(&gpu));

        let made = gpu.made_of(GpuKind::Texture);
        let made: Vec<_> = made.iter().map(|page| page.id).collect();
        assert_eq!(made.len(), 1, "the premise: the texture was made");
        assert_eq!(gpu.destroyed_of(GpuKind::Texture), made, "and given back");
    }

    /// **A page the device refuses to clear leaves neither its texture nor its view behind.**
    #[test]
    fn a_page_whose_clear_is_refused_gives_its_texture_and_view_back() {
        let gpu = FakeGpu::new();
        gpu.refuse_when(|ask| matches!(ask, Ask::WriteTexture(_)));

        assert!(!UiImageAtlas::with_size(64).ensure_atlas(&gpu));

        let made = gpu.made_of(GpuKind::Texture);
        let made: Vec<_> = made.iter().map(|page| page.id).collect();
        assert_eq!(made.len(), 1, "the premise: the texture was made");
        assert_eq!(
            gpu.destroyed_of(GpuKind::Texture),
            made,
            "the texture is given back"
        );
        assert_eq!(
            gpu.destroyed_of(GpuKind::TextureView).len(),
            gpu.made_of(GpuKind::TextureView).len(),
            "and its view"
        );
    }

    /// **The live page is numbered from 0 once made**; none before.
    #[test]
    fn live_page_is_none_before_the_first_page_and_0_after() {
        let gpu = FakeGpu::new();
        let atlas = UiImageAtlas::with_size(64);
        assert_eq!(atlas.live_page(), None);

        assert!(atlas.ensure_atlas(&gpu));

        assert_eq!(atlas.live_page(), Some(0));
    }
}
