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

//! The `glyphs_on_gpu` `DataSystem`: every glyph of every text rasterised once
//! and placed in the [`GlyphAtlas`] before the agents
//! run; a full atlas is built again from the glyphs in use.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use khora_core::ecs::entity::EntityId;
use khora_core::lane::OutputDeck;
use khora_core::renderer::GraphicsDevice;
use khora_core::sync::RwLockExt;
use khora_core::ui::text::{GlyphImage, GlyphKey, GlyphKind, GlyphRasterizer};
use khora_core::Runtime;

use crate::ecs::{Changed, ComponentKey, DataSystemRegistration, SystemContext, TickPhase, World};
use crate::ui::glyph_atlas::{LeftOut, Placement};
use crate::ui::{GlyphAtlas, UiTextLayout};
use crate::AssetStore;

/// The reader `glyphs_on_gpu` reads the store's font arrivals as.
const GLYPHS_ON_GPU: &str = "glyphs_on_gpu";

/// Makes every glyph of the layouts changed since `ctx.since` resident in the
/// glyph atlas.
///
/// It first registers with the rasteriser the fonts that landed in the store
/// or were replaced since its last run. An atlas
/// built again holds the glyphs of every layout.
pub(crate) fn glyphs_on_gpu(
    world: &mut World,
    runtime: &Runtime,
    _deck: &mut OutputDeck,
    ctx: SystemContext,
) {
    let (Some(device), Some(rasterizer), Some(atlas)) = (
        runtime.backends.get::<Arc<dyn GraphicsDevice>>(),
        runtime.backends.get::<Arc<dyn GlyphRasterizer>>(),
        runtime.resources.get::<Arc<GlyphAtlas>>(),
    ) else {
        return;
    };

    // A font whose file is new: registered, and its glyphs made again.
    let mut new = HashSet::new();
    let arrived = runtime
        .resources
        .get::<AssetStore>()
        .map(|store| {
            store
                .store::<khora_core::asset::font::Font>()
                .read_recovered()
                .changes(GLYPHS_ON_GPU)
                .arrived
        })
        .unwrap_or_default();
    for (font, handle) in arrived {
        if font == khora_core::asset::font::Font::BUILT_IN {
            continue;
        }
        if let Err(error) = rasterizer.register_font(font, Arc::from(&handle.data[..])) {
            log::warn!("glyphs_on_gpu: font {font} cannot be read: {error}");
        }
        atlas.forget_font(font);
        new.insert(font);
    }

    // Every glyph rasterised at most once a run, whatever path asks for it.
    let mut images = Images {
        rasterizer: rasterizer.as_ref(),
        made: HashMap::new(),
    };

    // The glyphs a full atlas left out are tried again once a glyph in
    // use goes out of use — only a glyph going away makes room.
    let mut rebuilt: Vec<GlyphKind> = Vec::new();
    let mut left_out: HashMap<GlyphKey, GlyphKind> = HashMap::new();
    let mut in_use: Option<Vec<GlyphKey>> = None;
    if let Some(before) = atlas.left_out() {
        let now = keys(world, |_, _| true);
        let now_set: HashSet<GlyphKey> = now.iter().copied().collect();
        if before.in_use.iter().any(|key| !now_set.contains(key)) {
            let mut kinds: Vec<GlyphKind> = before.glyphs.values().copied().collect();
            kinds.sort_by_key(|kind| *kind == GlyphKind::Color);
            kinds.dedup();
            for kind in kinds {
                rebuilt.push(kind);
                left_out.extend(rebuild(atlas, device.as_ref(), &mut images, &now, kind));
            }
        } else {
            left_out = before.glyphs;
        }
        in_use = Some(now);
    }

    // The glyphs of the layouts that changed, or whose font is new, each
    // rasterised once; a full atlas is built again from every glyph in use,
    // once a run per kind.
    let changed: HashSet<EntityId> = world
        .query::<(EntityId, Changed<UiTextLayout>)>()
        .since(ctx.since)
        .map(|(entity, _)| entity)
        .collect();
    let wanted = keys(world, |entity, layout| {
        changed.contains(&entity) || new.contains(&layout.font)
    });
    for key in wanted {
        if atlas.knows(&key) || left_out.contains_key(&key) {
            continue;
        }
        // Rasterised outside the atlas's lock.
        let Some(image) = images.get(&key) else {
            atlas.note_nothing(key);
            continue;
        };
        let kind = image.kind;
        match atlas.place(device.as_ref(), key, image) {
            Placement::Placed => {}
            Placement::NeverFits => {
                log::warn!(
                    "glyphs_on_gpu: glyph {} of font {} at {} px is larger than the glyph \
                     atlas: not drawn",
                    key.glyph,
                    key.font,
                    key.size_px()
                );
            }
            Placement::Full if rebuilt.contains(&kind) => {
                left_out.insert(key, kind);
            }
            Placement::Full => {
                rebuilt.push(kind);
                let now = in_use.get_or_insert_with(|| keys(world, |_, _| true));
                left_out.extend(rebuild(atlas, device.as_ref(), &mut images, now, kind));
            }
        }
    }

    // What was left out is remembered with the glyphs in use now.
    let in_use = if left_out.is_empty() {
        HashSet::new()
    } else {
        in_use
            .unwrap_or_else(|| keys(world, |_, _| true))
            .into_iter()
            .collect()
    };
    atlas.set_left_out(LeftOut {
        glyphs: left_out,
        in_use,
    });
}

/// The glyph images of one run, each rasterised at most once.
struct Images<'r> {
    rasterizer: &'r dyn GlyphRasterizer,
    made: HashMap<GlyphKey, Option<GlyphImage>>,
}

impl Images<'_> {
    /// Returns the image of `key`, rasterised the first time this run asks;
    /// `None` for a glyph that draws nothing.
    fn get(&mut self, key: &GlyphKey) -> Option<&GlyphImage> {
        let rasterizer = self.rasterizer;
        self.made
            .entry(*key)
            .or_insert_with(|| rasterizer.rasterize(key))
            .as_ref()
    }
}

/// Builds the atlas of `kind` again from the glyphs in use; returns those left
/// out.
///
/// Rasterises only glyphs of that kind or not yet rasterised, never one of the
/// other kind already placed nor one known to draw nothing.
fn rebuild(
    atlas: &GlyphAtlas,
    device: &dyn GraphicsDevice,
    images: &mut Images<'_>,
    in_use: &[GlyphKey],
    kind: GlyphKind,
) -> Vec<(GlyphKey, GlyphKind)> {
    let mut wanted = Vec::new();
    for key in in_use {
        let keep = match atlas.known(key) {
            Some(Some(slot)) => slot.kind == kind,
            Some(None) => false,
            None => true,
        };
        if !keep {
            continue;
        }
        match images.get(key) {
            Some(image) if image.kind == kind => wanted.push((*key, image.clone())),
            Some(_) => {}
            None => atlas.note_nothing(*key),
        }
    }
    atlas
        .rebuild(device, kind, &wanted)
        .into_iter()
        .map(|key| (key, kind))
        .collect()
}

/// Returns the keys of the glyphs of every layout `wanted` keeps, once each, in
/// layout order.
///
/// A glyph is keyed at its layout's font and size and binned by its x, since a
/// text's origin is snapped to whole pixels when drawn.
fn keys(world: &World, wanted: impl Fn(EntityId, &UiTextLayout) -> bool) -> Vec<GlyphKey> {
    let mut seen = HashSet::new();
    let mut keys = Vec::new();
    for (entity, layout) in world.query::<(EntityId, &UiTextLayout)>() {
        if !wanted(entity, layout) {
            continue;
        }
        for glyph in &layout.glyphs {
            let key = GlyphKey::new(layout.font, glyph.id, layout.size_px, glyph.x);
            if seen.insert(key) {
                keys.push(key);
            }
        }
    }
    keys
}

inventory::submit! {
    DataSystemRegistration {
        name: "glyphs_on_gpu",
        phase: TickPhase::PreExtract,
        run: glyphs_on_gpu,
        order_hint: 0,
        runs_after: &["ui_text_layout"],
        observes: &[ComponentKey::of::<UiTextLayout>],
        role: crate::ecs::Role::Upkeep,
    }
}

#[cfg(test)]
mod tests;
