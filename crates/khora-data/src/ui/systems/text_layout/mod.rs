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

//! The `ui_text_layout` `DataSystem`: each `UiText` shaped into a
//! [`UiTextLayout`] through the runtime's `TextShaper`,
//! and shaped again only when the text or its font changes.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use khora_core::asset::font::Font;
use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::lane::OutputDeck;
use khora_core::sync::RwLockExt;
use khora_core::ui::text::{ShapeRequest, TextShaper};
use khora_core::Runtime;

use crate::assets::Assets;
use crate::ecs::{
    AssetRef, Changed, ComponentKey, DataSystemRegistration, SystemContext, TickPhase, World,
};
use crate::ui::{UiText, UiTextLayout};
use crate::AssetStore;

/// The reader `ui_text_layout` reads the store's font arrivals as.
const TEXT_LAYOUT: &str = "ui_text_layout";

/// Shapes the texts whose `UiText` or font changed since its last run.
///
/// A font changes when it lands in the store, is replaced or goes; the
/// fonts that arrived are registered with the shaper first.
pub(crate) fn ui_text_layout(
    world: &mut World,
    runtime: &Runtime,
    _deck: &mut OutputDeck,
    ctx: SystemContext,
) {
    let Some(shaper) = runtime.backends.get::<Arc<dyn TextShaper>>() else {
        return;
    };
    let store = runtime.resources.get::<AssetStore>();

    // The fonts whose file is new — landed, or replaced by a hot reload —
    // registered once each, whatever number of texts use them.
    let (arrived, gone) = store
        .map(|store| {
            let changes = store.store::<Font>().read_recovered().changes(TEXT_LAYOUT);
            (changes.arrived, changes.gone)
        })
        .unwrap_or_default();
    let mut readable: HashMap<AssetUUID, bool> = HashMap::new();
    for (font, handle) in arrived {
        if font == Font::BUILT_IN {
            continue;
        }
        let registered = match shaper.register_font(font, Arc::from(&handle.data[..])) {
            Ok(_) => true,
            Err(error) => {
                log::warn!("ui_text_layout: font {font} cannot be read: {error}");
                false
            }
        };
        readable.insert(font, registered);
    }
    let gone: HashSet<AssetUUID> = gone
        .into_iter()
        .filter(|font| *font != Font::BUILT_IN)
        .collect();

    // The texts to shape: their text changed, or their font arrived or
    // went — the shaper holds one file per font, so every text in that
    // font is shaped with the registered file.
    let mut dirty: HashSet<EntityId> = world
        .query::<(EntityId, Changed<UiText>)>()
        .since(ctx.since)
        .map(|(entity, _)| entity)
        .collect();
    if !readable.is_empty() || !gone.is_empty() {
        dirty.extend(
            world
                .query::<(EntityId, &UiText)>()
                .filter(|(_, text)| {
                    let font = font_uuid(text);
                    readable.contains_key(&font) || gone.contains(&font)
                })
                .map(|(entity, _)| entity),
        );
    }
    // Written in one order whatever the hash seed: attaching a layout moves
    // the entity's row, and the rows' order is the order things draw in.
    let mut dirty: Vec<EntityId> = dirty.into_iter().collect();
    dirty.sort_by_key(|entity| (entity.index, entity.generation));

    let fonts = store.map(AssetStore::store::<Font>);
    let fonts = fonts.as_ref().map(|fonts| fonts.read_recovered());
    let fonts = fonts.as_deref();

    // A layout outlives nothing it was made from: its text gone, or the
    // font it needs gone from the store. Removing a component moves a
    // row — it is not a write — so this is checked for every layout.
    let stale: Vec<EntityId> = world
        .query::<(EntityId, &UiTextLayout)>()
        .map(|(entity, _)| entity)
        .filter(|entity| {
            dirty
                .binary_search_by_key(&(entity.index, entity.generation), |e| {
                    (e.index, e.generation)
                })
                .is_err()
                && font_of(world, fonts, *entity).is_none()
        })
        .collect();

    // Shape what is dirty; a text that cannot be shaped has no layout.
    let mut shaped = Vec::new();
    let mut unshaped = stale;
    for entity in dirty {
        let Some(text) = world.get::<UiText>(entity) else {
            unshaped.push(entity);
            continue;
        };
        let Some(font) = font_of(world, fonts, entity) else {
            unshaped.push(entity);
            continue;
        };
        if readable.get(&font) == Some(&false) {
            unshaped.push(entity);
            continue;
        }
        let request = ShapeRequest {
            text: &text.content,
            font,
            size_px: text.size,
            max_width: None,
        };
        match shaper.shape(&request) {
            Ok(text_layout) => shaped.push((
                entity,
                UiTextLayout {
                    font,
                    size_px: request.size_px,
                    size: text_layout.size,
                    lines: text_layout.lines,
                    glyphs: text_layout.glyphs,
                },
            )),
            Err(error) => {
                // Logged when the text or its font changes, not every frame:
                // an unchanged text is not shaped again.
                log::warn!("ui_text_layout: {entity:?} cannot be shaped: {error}");
                unshaped.push(entity);
            }
        }
    }

    for (entity, layout) in shaped {
        if world.get::<UiTextLayout>(entity).is_some() {
            world.set_component(entity, layout);
        } else if let Err(error) = world.add_component(entity, layout) {
            log::warn!("ui_text_layout: attaching the layout of {entity:?} failed: {error:?}");
        }
    }
    for entity in unshaped {
        if world.get::<UiTextLayout>(entity).is_some() {
            let _ = world.remove_component::<UiTextLayout>(entity);
        }
    }
}

/// Returns the font `entity`'s text is shaped with, `None` while `fonts` lacks it.
///
/// The built-in font needs no copy in the store.
fn font_of(world: &World, fonts: Option<&Assets<Font>>, entity: EntityId) -> Option<AssetUUID> {
    let font = font_uuid(world.get::<UiText>(entity)?);
    if font == Font::BUILT_IN {
        return Some(Font::BUILT_IN);
    }
    fonts
        .is_some_and(|fonts| fonts.contains(&font))
        .then_some(font)
}

/// Returns the uuid of the font `text` is shaped in: [`Font::BUILT_IN`] when it names none.
fn font_uuid(text: &UiText) -> AssetUUID {
    text.font.as_ref().map_or(Font::BUILT_IN, AssetRef::uuid)
}

inventory::submit! {
    DataSystemRegistration {
        name: "ui_text_layout",
        phase: TickPhase::PreExtract,
        run: ui_text_layout,
        order_hint: 0,
        runs_after: &["asset_resolver"],
        observes: &[ComponentKey::of::<UiText>],
        role: crate::ecs::Role::Upkeep,
    }
}

#[cfg(test)]
mod tests;
