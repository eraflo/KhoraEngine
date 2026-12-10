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

//! The image a UI element shows.

use khora_core::renderer::api::resource::CpuTexture;
use khora_macros::Component;

use crate::ecs::AssetRef;

/// Visual image of a UI element.
#[derive(Debug, Clone, Default, PartialEq, Component)]
#[component(domain = Ui)]
pub struct UiImage {
    /// The image shown; `None` (the default) draws the element's box alone.
    pub texture: Option<AssetRef<CpuTexture>>,
}

impl UiImage {
    /// Returns the core UI image type.
    pub fn to_core(&self) -> khora_core::ui::types::UiImage {
        khora_core::ui::types::UiImage {
            texture: self.texture.as_ref().map(AssetRef::uuid),
        }
    }
}
