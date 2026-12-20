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

//! A tile's context menu in the asset browser: "Assign to selected" offered
//! for every kind that assigns, and carried out as that kind assigns.

use std::sync::{Arc, Mutex};

use khora_sdk::editor_ui::{
    AssetEntry, EditorPanel, EditorState, FontFamilyHint, Interaction, TextAlign, UiBuilder,
    UiTheme,
};
use khora_sdk::khora_core::asset::{AssetUUID, Material, StandardMaterial};
use khora_sdk::khora_data::ecs::AssetRef;
use khora_sdk::GameWorld;

use super::target;
use crate::commands::assign_queued_assets;
use crate::hot_reload::collect_asset_entries;
use crate::panels::asset_browser::AssetBrowserPanel;
use crate::tests::gltf_fixture::{file_entry, GltfProject};

const ASSIGN: &str = "Assign to selected";

/// A frame of the browser over a 1600 × 1000 panel: every context menu
/// opens, each button it shows is kept, and the entry `choose` is picked.
#[derive(Default)]
struct MenuUi {
    choose: Option<&'static str>,
    offered: Vec<String>,
}

impl UiBuilder for MenuUi {
    fn paint_rect_filled(&mut self, _: [f32; 2], _: [f32; 2], _: [f32; 4], _: f32) {}
    fn paint_rect_stroke(&mut self, _: [f32; 2], _: [f32; 2], _: [f32; 4], _: f32, _: f32) {}
    fn paint_line(&mut self, _: [f32; 2], _: [f32; 2], _: [f32; 4], _: f32) {}
    fn paint_circle_filled(&mut self, _: [f32; 2], _: f32, _: [f32; 4]) {}
    fn paint_circle_stroke(&mut self, _: [f32; 2], _: f32, _: [f32; 4], _: f32) {}
    fn paint_text(&mut self, _: [f32; 2], _: [f32; 4], _: &str) {}
    fn paint_text_styled(
        &mut self,
        _: [f32; 2],
        _: &str,
        _: f32,
        _: [f32; 4],
        _: FontFamilyHint,
        _: TextAlign,
    ) {
    }
    fn paint_path_filled(&mut self, _: &[[f32; 2]], _: [f32; 4]) {}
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
    fn button(&mut self, text: &str) -> bool {
        self.offered.push(text.to_owned());
        self.choose == Some(text)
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
    fn context_menu_last(&mut self, f: &mut dyn FnMut(&mut dyn UiBuilder)) {
        f(self);
    }
    fn viewport_image(
        &mut self,
        _: khora_sdk::ViewportTextureHandle,
        _: [f32; 2],
    ) -> Option<[f32; 2]> {
        None
    }
}

/// A browser over a project listing `entries`, on its root folder.
fn browsing(entries: Vec<AssetEntry>) -> (AssetBrowserPanel, Arc<Mutex<EditorState>>) {
    let state = Arc::new(Mutex::new(EditorState {
        project_folder: Some("project".to_owned()),
        asset_entries: entries,
        asset_epoch: 1,
        ..EditorState::default()
    }));
    let panel = AssetBrowserPanel::new(Arc::clone(&state), UiTheme::default());
    (panel, state)
}

/// Whether the menus of a browser listing only `entry` offer "Assign to selected".
fn assign_offered(entry: AssetEntry) -> bool {
    let (mut panel, _state) = browsing(vec![entry]);
    let mut ui = MenuUi::default();
    panel.ui(&mut ui);
    ui.offered.iter().any(|label| label == ASSIGN)
}

/// **"Assign to selected" is offered for every kind that assigns**: a
/// texture's tile and a material's offer it; a sound's, which assigns
/// nothing, does not.
#[test]
fn assign_to_selected_is_offered_for_every_assignable_kind() {
    assert!(
        assign_offered(file_entry("materials/steel.kmat", "material")),
        "a material's menu offers it"
    );
    assert!(
        assign_offered(file_entry("textures/wood.png", "texture")),
        "a texture's menu offers it"
    );
    assert!(
        !assign_offered(file_entry("sounds/beep.wav", "sound")),
        "a sound's menu offers it"
    );
}

/// **Assigning a texture from its menu gives the selection an inline
/// material** whose base colour is the texture.
#[test]
fn assigning_a_texture_from_its_menu_gives_an_inline_material() {
    const WOOD: &str = "textures/wood.png";
    let project = GltfProject::with("menu-assign-texture", &[(WOOD, "PNG")]);
    let wood = project.uuid(WOOD);
    let entries = collect_asset_entries(&project.vfs.lock().expect("the project"));
    let mut world = GameWorld::new();
    let selected = target(&mut world);
    let (mut panel, state) = browsing(entries);
    state.lock().expect("the editor state").select(selected);

    panel.ui(&mut MenuUi {
        choose: Some(ASSIGN),
        offered: Vec::new(),
    });
    assign_queued_assets(Some(&project.vfs), &mut world, &state);

    let texture: Option<AssetUUID> = match world
        .get_component::<AssetRef<Box<dyn Material>>>(selected)
    {
        Some(AssetRef::Local(inline)) => {
            inline
                .material()
                .as_any()
                .downcast_ref::<StandardMaterial>()
                .expect("an inline standard material")
                .base_color_texture
        }
        Some(AssetRef::Asset(uuid)) => panic!("the selection wears the material asset {uuid:?}"),
        Some(AssetRef::Made(uuid)) => {
            panic!("the selection wears a material made in code {uuid:?}")
        }
        None => panic!("nothing was assigned"),
    };
    assert_eq!(texture, Some(wood), "the inline material names the texture");
}

/// **"Assign to selected" gives the asset to every entity selected**, not
/// to one of them.
#[test]
fn assigning_from_the_menu_gives_every_selected_entity_the_asset() {
    const WOOD: &str = "textures/wood.png";
    let project = GltfProject::with("menu-assign-to-several", &[(WOOD, "PNG")]);
    let entries = collect_asset_entries(&project.vfs.lock().expect("the project"));
    let mut world = GameWorld::new();
    let (first, second) = (target(&mut world), target(&mut world));
    let (mut panel, state) = browsing(entries);
    {
        let mut state = state.lock().expect("the editor state");
        state.selection.insert(first);
        state.selection.insert(second);
    }

    panel.ui(&mut MenuUi {
        choose: Some(ASSIGN),
        offered: Vec::new(),
    });
    assign_queued_assets(Some(&project.vfs), &mut world, &state);

    let bare: Vec<_> = [first, second]
        .into_iter()
        .filter(|entity| {
            (world.get_component::<AssetRef<Box<dyn Material>>>(*entity))
                .is_none_or(|material| !matches!(material, AssetRef::Local(_)))
        })
        .collect();
    assert!(bare.is_empty(), "selected but given nothing: {bare:?}");
}
