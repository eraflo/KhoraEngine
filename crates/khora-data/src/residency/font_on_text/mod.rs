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

//! `FontsOnText`: every font a text names, registered with the runtime's text
//! shaper and glyph rasteriser, its copy kept in the asset store as
//! `Assets<FontOnText>`.

use std::sync::{Arc, RwLock};

use khora_core::asset::font::Font;
use khora_core::asset::{AssetUUID, Stored};
use khora_core::residency::{DeviceClass, Residency, ResidencyError};
use khora_core::sync::RwLockExt;
use khora_core::ui::text::{FontError, GlyphRasterizer, TextShaper};
use khora_core::Runtime;

use crate::assets::Assets;
use crate::AssetStore;

/// A font's copy on the text backends: the file both were given, under its uuid.
///
/// While it lives, the backends hold this file under the font's uuid, unless
/// a newer copy replaced it.
#[derive(Debug, Clone)]
pub struct FontOnText {
    /// The font's uuid, the name the backends hold it by.
    pub id: AssetUUID,
    /// The font file, one `Arc` shared by the shaper and the rasteriser.
    pub data: Arc<[u8]>,
}

impl Stored for FontOnText {}

/// The residency of fonts on the text backends.
///
/// A font is registered on the rasteriser, then on the shaper. The engine's
/// pair reads the first face of a file by one rule, but an application may
/// bring its own shaper: when the shaper refuses a file the rasteriser took,
/// the rasteriser is put back on the font's copy, or left without the font
/// when it has none, so both backends always hold one file for a uuid.
pub struct FontsOnText;

impl Residency for FontsOnText {
    const NAME: &'static str = "font_on_text";
    const DEVICE: DeviceClass = DeviceClass::Cpu;
    type Source = Font;
    type Resident = FontOnText;
    type Form = ();
    type Target<'a> = FontBackends<'a>;

    fn target(runtime: &Runtime) -> Option<FontBackends<'_>> {
        let backends = FontBackends {
            shaper: runtime
                .backends
                .get::<Arc<dyn TextShaper>>()
                .map(|shaper| shaper.as_ref()),
            rasterizer: runtime
                .backends
                .get::<Arc<dyn GlyphRasterizer>>()
                .map(|rasterizer| rasterizer.as_ref()),
            copies: None,
        };
        (backends.shaper.is_some() || backends.rasterizer.is_some()).then_some(FontBackends {
            copies: runtime
                .resources
                .get::<AssetStore>()
                .map(AssetStore::store::<FontOnText>),
            ..backends
        })
    }

    fn make(
        uuid: AssetUUID,
        font: &Font,
        _form: (),
        backends: &mut FontBackends<'_>,
    ) -> Result<FontOnText, ResidencyError> {
        if uuid == Font::BUILT_IN {
            return Err(ResidencyError::refused(
                Self::NAME,
                format!("font {uuid}: the built-in font's uuid is the backends' own"),
            ));
        }
        let data: Arc<[u8]> = Arc::from(&font.data[..]);
        let unreadable = |error: FontError| {
            ResidencyError::refused(Self::NAME, format!("font {uuid} cannot be read: {error}"))
        };
        if let Some(rasterizer) = backends.rasterizer {
            rasterizer
                .register_font(uuid, Arc::clone(&data))
                .map_err(unreadable)?;
        }
        if let Some(shaper) = backends.shaper {
            if let Err(error) = shaper.register_font(uuid, Arc::clone(&data)) {
                if let Some(rasterizer) = backends.rasterizer {
                    backends.put_back(rasterizer, uuid, &data);
                }
                return Err(unreadable(error));
            }
        }
        Ok(FontOnText { id: uuid, data })
    }

    fn release(copy: &FontOnText, backends: &mut FontBackends<'_>) {
        if let Some(rasterizer) = backends.rasterizer {
            rasterizer.unregister_font(copy.id, &copy.data);
        }
        if let Some(shaper) = backends.shaper {
            shaper.unregister_font(copy.id, &copy.data);
        }
    }
}

crate::register_residency!(FontsOnText, wanted = Named);

/// What a font is registered on: the runtime's text backends, each when it has one.
pub struct FontBackends<'a> {
    /// The text shaper, if the runtime has one.
    pub shaper: Option<&'a dyn TextShaper>,
    /// The glyph rasteriser, if the runtime has one.
    pub rasterizer: Option<&'a dyn GlyphRasterizer>,
    /// The fonts' copies, what a refused file puts the backends back on.
    pub copies: Option<Arc<RwLock<Assets<FontOnText>>>>,
}

impl FontBackends<'_> {
    /// Puts `rasterizer` back on the copy of `uuid`, after it took `data`,
    /// a file the shaper refused; without a copy, takes `data` off it.
    fn put_back(&self, rasterizer: &dyn GlyphRasterizer, uuid: AssetUUID, data: &Arc<[u8]>) {
        let held = self.copies.as_ref().and_then(|copies| {
            copies
                .read_recovered()
                .get(&uuid)
                .map(|copy| Arc::clone(&copy.data))
        });
        match held {
            // It read this file before: it reads it again.
            Some(held) => {
                if let Err(error) = rasterizer.register_font(uuid, held) {
                    log::error!("font {uuid}: its copy cannot be read again: {error}");
                }
            }
            None => rasterizer.unregister_font(uuid, data),
        }
    }
}

#[cfg(test)]
mod tests;
