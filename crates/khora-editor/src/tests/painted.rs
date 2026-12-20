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

//! What a panel paints as text — words and icons — with where and how large,
//! through a builder no pointer reaches: nothing is hovered, clicked or opened.

use std::sync::{Arc, Mutex};

use khora_sdk::editor_ui::{
    AssetEntry, EditorPanel, EditorState, FontFamilyHint, Interaction, TextAlign, UiBuilder,
    UiTheme,
};

use crate::panels::asset_browser::AssetBrowserPanel;

/// The left edge of the browser's tile grid in a [`Painted`] frame: the sidebar is left of it.
const GRID_LEFT: f32 = 220.0;

/// The smallest size a tile's own icon is painted at; every other icon of the browser is smaller.
const TILE_ICON_MIN: f32 = 18.0;

/// One paint the unclipped overlay layer is asked for.
enum OverlayPaint {
    /// A filled rect, of this colour.
    Fill([f32; 4]),
    /// A text, of this colour, in this font.
    Text(String, [f32; 4], FontFamilyHint),
}

/// A frame over a 1600 × 1000 panel that keeps every text it is asked to
/// paint: `(top-left, text, size, font)`, in order.
#[derive(Default)]
pub(crate) struct Painted {
    texts: Vec<([f32; 2], String, f32, FontFamilyHint)>,
    /// What the unclipped overlay layer is asked to paint, in order.
    overlays: Vec<OverlayPaint>,
}

impl Painted {
    /// Returns every icon glyph painted at `size` or larger with its left edge at `left` or right of it.
    pub(crate) fn icons_from(&self, left: f32, size: f32) -> Vec<String> {
        self.texts
            .iter()
            .filter(|(at, _, painted, family)| {
                *family == FontFamilyHint::Icons && at[0] >= left && *painted >= size
            })
            .map(|(_, text, _, _)| text.clone())
            .collect()
    }

    /// Returns the colour of each icon glyph painted in the overlay layer.
    pub(crate) fn overlay_icons(&self) -> Vec<(String, [f32; 4])> {
        self.overlays
            .iter()
            .filter_map(|paint| match paint {
                OverlayPaint::Text(glyph, color, FontFamilyHint::Icons) => {
                    Some((glyph.clone(), *color))
                }
                _ => None,
            })
            .collect()
    }

    /// Returns the colour of each rect filled in the overlay layer, in order.
    pub(crate) fn overlay_fills(&self) -> Vec<[f32; 4]> {
        self.overlays
            .iter()
            .filter_map(|paint| match paint {
                OverlayPaint::Fill(color) => Some(*color),
                OverlayPaint::Text(..) => None,
            })
            .collect()
    }
}

impl UiBuilder for Painted {
    fn paint_rect_filled(&mut self, _: [f32; 2], _: [f32; 2], _: [f32; 4], _: f32) {}
    fn paint_rect_stroke(&mut self, _: [f32; 2], _: [f32; 2], _: [f32; 4], _: f32, _: f32) {}
    fn paint_line(&mut self, _: [f32; 2], _: [f32; 2], _: [f32; 4], _: f32) {}
    fn paint_circle_filled(&mut self, _: [f32; 2], _: f32, _: [f32; 4]) {}
    fn paint_circle_stroke(&mut self, _: [f32; 2], _: f32, _: [f32; 4], _: f32) {}
    fn paint_text(&mut self, at: [f32; 2], _: [f32; 4], text: &str) {
        self.texts
            .push((at, text.to_owned(), 0.0, FontFamilyHint::Proportional));
    }
    fn paint_text_styled(
        &mut self,
        at: [f32; 2],
        text: &str,
        size: f32,
        _: [f32; 4],
        family: FontFamilyHint,
        _: TextAlign,
    ) {
        self.texts.push((at, text.to_owned(), size, family));
    }
    fn paint_path_filled(&mut self, _: &[[f32; 2]], _: [f32; 4]) {}
    fn overlay_rect_filled(&mut self, _: [f32; 2], _: [f32; 2], color: [f32; 4], _: f32) {
        self.overlays.push(OverlayPaint::Fill(color));
    }
    fn overlay_text(
        &mut self,
        _: [f32; 2],
        text: &str,
        _: f32,
        color: [f32; 4],
        family: FontFamilyHint,
    ) {
        self.overlays
            .push(OverlayPaint::Text(text.to_owned(), color, family));
    }
    fn interact_rect(&mut self, _: &str, _: [f32; 4]) -> Interaction {
        Interaction::default()
    }
    fn region_at(&mut self, _: &str, _: [f32; 4], f: &mut dyn FnMut(&mut dyn UiBuilder)) {
        f(self);
    }
    fn cursor_pos(&self) -> [f32; 2] {
        [0.0, 0.0]
    }
    fn allocate_size(&mut self, size: [f32; 2]) -> [f32; 4] {
        [0.0, 0.0, size[0], size[1]]
    }
    fn panel_rect(&self) -> [f32; 4] {
        [0.0, 0.0, 1600.0, 1000.0]
    }
    fn screen_rect(&self) -> [f32; 4] {
        [0.0, 0.0, 1600.0, 1000.0]
    }
    fn available_width(&self) -> f32 {
        1600.0
    }
    fn available_height(&self) -> f32 {
        1000.0
    }
    fn heading(&mut self, _: &str) {}
    fn label(&mut self, _: &str) {}
    fn colored_label(&mut self, _: [f32; 4], _: &str) {}
    fn colored_label_with_tooltip(&mut self, _: [f32; 4], _: &str, _: &str) {}
    fn small_label(&mut self, _: &str) {}
    fn monospace(&mut self, _: &str) {}
    fn button(&mut self, _: &str) -> bool {
        false
    }
    fn small_button(&mut self, _: &str) -> bool {
        false
    }
    fn selectable_label(&mut self, _: bool, _: &str) -> bool {
        false
    }
    fn selectable_label_double_clicked(&mut self, _: bool, _: &str) -> bool {
        false
    }
    fn checkbox(&mut self, _: &mut bool, _: &str) -> bool {
        false
    }
    fn drag_value_f32(&mut self, _: &str, _: &mut f32, _: f32) -> bool {
        false
    }
    fn slider_f32(&mut self, _: &str, _: &mut f32, _: f32, _: f32) -> bool {
        false
    }
    fn text_edit_singleline(&mut self, _: &mut String) -> bool {
        false
    }
    fn vec3_editor(&mut self, _: &str, _: &mut [f32; 3], _: f32) -> bool {
        false
    }
    fn color_edit(&mut self, _: &str, _: &mut [f32; 4]) -> bool {
        false
    }
    fn combo_box(&mut self, _: &str, _: &str, _: &mut usize, _: &[&str]) -> bool {
        false
    }
    fn horizontal(&mut self, f: &mut dyn FnMut(&mut dyn UiBuilder)) {
        f(self);
    }
    fn vertical(&mut self, f: &mut dyn FnMut(&mut dyn UiBuilder)) {
        f(self);
    }
    fn collapsing(&mut self, _: &str, _: bool, f: &mut dyn FnMut(&mut dyn UiBuilder)) {
        f(self);
    }
    fn indent(&mut self, _: &str, f: &mut dyn FnMut(&mut dyn UiBuilder)) {
        f(self);
    }
    fn scroll_area(&mut self, _: &str, f: &mut dyn FnMut(&mut dyn UiBuilder)) {
        f(self);
    }
    fn pointer_position(&self) -> Option<[f32; 2]> {
        None
    }
    fn separator(&mut self) {}
    fn spacing(&mut self, _: f32) {}
    fn is_last_item_double_clicked(&self) -> bool {
        false
    }
    fn is_last_item_hovered(&self) -> bool {
        false
    }
    fn is_last_item_enter_pressed(&self) -> bool {
        false
    }
    fn is_last_item_escape_pressed(&self) -> bool {
        false
    }
    // No menu is open in this frame.
    fn context_menu_last(&mut self, _: &mut dyn FnMut(&mut dyn UiBuilder)) {}
    fn viewport_image(
        &mut self,
        _: khora_sdk::ViewportTextureHandle,
        _: [f32; 2],
    ) -> Option<[f32; 2]> {
        None
    }
}

/// Returns the glyph of each tile icon one frame of the asset browser paints over a project listing `entries`.
pub(crate) fn browser_tile_icons(entries: Vec<AssetEntry>) -> Vec<String> {
    let state = Arc::new(Mutex::new(EditorState {
        project_folder: Some("project".to_owned()),
        asset_entries: entries,
        asset_epoch: 1,
        ..EditorState::default()
    }));
    let mut panel = AssetBrowserPanel::new(state, UiTheme::default());
    let mut painted = Painted::default();
    panel.ui(&mut painted);
    painted.icons_from(GRID_LEFT, TILE_ICON_MIN)
}
