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

//! `ImageOnGpu`: every image a `UiImage` names, a rect of a page of the
//! [`UiImageAtlas`], made by the residency runner before the agents run.
//!
//! The atlas packs rects one after the other and frees none alone. A rect
//! released is room lost on its page; once a page holds some and an image
//! finds no room, the runner reclaims: a fresh page is started, and the rects
//! still wanted are carried onto it by the device, so what is drawn stays
//! drawn. The old page is destroyed once its last rect is released, at the
//! maintenance.

mod ui_image_rect;

use std::sync::Arc;

use khora_core::asset::AssetUUID;
use khora_core::renderer::api::resource::CpuTexture;
use khora_core::renderer::GraphicsDevice;
use khora_core::residency::{DeviceClass, Residency, ResidencyError};
use khora_core::Runtime;

use crate::ui::UiImageAtlas;

pub use ui_image_rect::UiImageRect;

/// A UI image, as a rect of a page of the GPU atlas.
pub struct ImageOnGpu;

impl Residency for ImageOnGpu {
    const NAME: &'static str = "image_on_gpu";
    const DEVICE: DeviceClass = DeviceClass::Gpu;
    type Source = CpuTexture;
    type Resident = UiImageRect;
    type Form = ();
    type Target<'a> = AtlasTarget<'a>;

    /// The runtime's graphics device and UI atlas; `None` while either is missing.
    fn target(runtime: &Runtime) -> Option<AtlasTarget<'_>> {
        let device = runtime.look_up::<Arc<dyn GraphicsDevice>>()?;
        let atlas = runtime.resources.get::<Arc<UiImageAtlas>>()?;
        Some(AtlasTarget {
            device: &**device,
            atlas,
        })
    }

    /// Places the image on the live page: refused when no page could ever
    /// hold it, short of room when the live page is full.
    fn make(
        _uuid: AssetUUID,
        source: &CpuTexture,
        _form: (),
        target: &mut AtlasTarget<'_>,
    ) -> Result<UiImageRect, ResidencyError> {
        target.atlas.place(target.device, source)
    }

    /// Tells the atlas the rect is not drawn: room lost on the live page, or
    /// one rect fewer holding a retired page alive.
    fn release(copy: &UiImageRect, target: &mut AtlasTarget<'_>) {
        target.atlas.release(target.device, copy);
    }

    /// Starts a fresh page when the live one holds room lost to released rects.
    fn reclaim(target: &mut AtlasTarget<'_>) -> bool {
        target.atlas.reclaim(target.device)
    }

    /// Copies the rect from its page onto the live one, on the device.
    fn carry(
        copy: &UiImageRect,
        target: &mut AtlasTarget<'_>,
    ) -> Option<Result<UiImageRect, ResidencyError>> {
        Some(target.atlas.carry(target.device, copy))
    }
}

/// What an image is placed on: the UI atlas, and the device its pages live on.
pub struct AtlasTarget<'a> {
    /// The device the atlas pages belong to.
    pub device: &'a dyn GraphicsDevice,
    /// The atlas the image is placed in.
    pub atlas: &'a UiImageAtlas,
}

crate::register_residency!(ImageOnGpu, wanted = NamedBy(&["UiImage"]));
