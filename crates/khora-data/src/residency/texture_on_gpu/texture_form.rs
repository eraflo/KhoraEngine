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

//! [`TextureForm`]: how a texture's GPU copy is read, as linear data or as sRGB colour.

use khora_core::residency::Form;

/// How a material reads a texture: as linear data, the base form, or as sRGB colour, a view of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextureForm {
    /// Values sampled verbatim: normal, metallic-roughness, occlusion and specular-strength maps.
    Linear,
    /// sRGB-encoded colour the sampler linearises: base-colour, emissive and specular-colour maps.
    Srgb,
}

impl Form for TextureForm {
    const BASE: Self = TextureForm::Linear;
    const ALL: &'static [Self] = &[TextureForm::Linear, TextureForm::Srgb];

    fn label(self) -> &'static str {
        match self {
            TextureForm::Linear => "",
            TextureForm::Srgb => "srgb",
        }
    }
}
