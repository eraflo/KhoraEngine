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

//! [`UiImageRect`]: a UI image's device copy, a rect of a page of the UI atlas.

use khora_core::asset::Stored;
use khora_core::renderer::api::util::AtlasRect;

/// A UI image placed in the UI atlas: its rect, on the page it was placed on.
///
/// Kept in the asset store under the image's uuid, as `Assets<UiImageRect>`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiImageRect {
    /// Where the image is on its page, in UV coordinates.
    pub rect: AtlasRect,
    /// The atlas page the rect is on.
    pub page: u32,
}

impl Stored for UiImageRect {}
