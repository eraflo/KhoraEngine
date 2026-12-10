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

//! The typography of a UI text element.

use khora_core::asset::font::Font;
use khora_core::math::Vec4;
use khora_macros::Component;

use crate::ecs::AssetRef;

/// Typography settings for a text element.
#[derive(Debug, Clone, PartialEq, Component)]
#[component(domain = Ui)]
pub struct UiText {
    /// The string to display.
    pub content: String,
    /// The font asset the text is shaped in; `None` (the default) for the
    /// engine's built-in face.
    pub font: Option<AssetRef<Font>>,
    /// Font size in pixels.
    pub size: f32,
    /// Text color RGBA.
    pub color: Vec4,
}

impl UiText {
    /// Returns the core UI text type, whose font is [`Font::BUILT_IN`] when
    /// the text names none.
    pub fn to_core(&self) -> khora_core::ui::types::UiText {
        khora_core::ui::types::UiText {
            content: self.content.clone(),
            font: self.font.as_ref().map_or(Font::BUILT_IN, AssetRef::uuid),
            size: self.size,
            color: self.color,
        }
    }
}

impl Default for UiText {
    fn default() -> Self {
        Self {
            content: String::new(),
            font: None,
            size: 16.0,
            color: Vec4::new(0.0, 0.0, 0.0, 1.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use khora_core::asset::AssetUUID;

    #[test]
    fn a_default_text_uses_the_built_in_font() {
        let text = UiText::default();
        assert_eq!(text.font, None, "a new text names no font asset");
        assert_eq!(text.to_core().font, Font::BUILT_IN);
    }

    #[test]
    fn a_text_naming_a_font_carries_its_uuid_to_the_core_type() {
        let font = AssetUUID::new_v5("fonts/body.ttf");
        let text = UiText {
            font: Some(AssetRef::Asset(font)),
            ..Default::default()
        };
        assert_eq!(text.to_core().font, font);
    }
}
