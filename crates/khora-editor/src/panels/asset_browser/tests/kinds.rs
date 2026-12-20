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

//! The browser by kind: the sidebar lists the kinds the project holds, a
//! kind filter keeps that kind only, and each tile shows its kind's look and
//! its file's extension.

use std::sync::{Arc, Mutex};

use khora_sdk::editor_ui::{AssetEntry, EditorState, Icon, UiTheme};
use khora_sdk::khora_core::asset::{kinds, AssetKind};

use super::super::AssetBrowserPanel;
use crate::tests::gltf_fixture::{file_entry, part_entry};
use crate::tests::painted::{browser_tile_icons, Painted};

khora_sdk::khora_core::register_asset_kind!(
    /// A game's own kind with a look of its own.
    pub const RELIC = "relic", icon = Sparkles, plural = "Relics"
);

khora_sdk::khora_core::register_asset_kind!(
    /// A game's own kind that declares no look.
    pub const TOTEM = "totem"
);

/// A browser over a project listing `entries`, on its root folder, with no
/// filter or search.
fn browsing(entries: Vec<AssetEntry>) -> AssetBrowserPanel {
    let state = Arc::new(Mutex::new(EditorState {
        project_folder: Some("project".to_owned()),
        asset_entries: entries,
        asset_epoch: 1,
        ..EditorState::default()
    }));
    let mut panel = AssetBrowserPanel::new(state, UiTheme::default());
    panel.rescan_if_needed();
    panel
}

/// The names of the grid's tiles, in order.
fn tile_names(panel: &AssetBrowserPanel) -> Vec<String> {
    panel
        .grid_tiles()
        .into_iter()
        .map(|idx| panel.flat[idx].name.clone())
        .collect()
}

/// The index in the browser's list of the file at `path`, not of one of its parts.
fn file_at(panel: &AssetBrowserPanel, path: &str) -> usize {
    panel
        .flat
        .iter()
        .position(|asset| asset.rel_path == path && asset.container.is_none())
        .unwrap_or_else(|| panic!("`{path}` is listed"))
}

/// The relative luminance of an sRGB colour, as WCAG defines it.
fn luminance(rgb: [f32; 3]) -> f32 {
    let linear = |c: f32| {
        if c <= 0.039_28 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
}

/// The WCAG contrast ratio of `ink` (its alpha laid over `ground`) against `ground`.
fn contrast(ink: [f32; 4], ground: [f32; 4]) -> f32 {
    let laid = [0, 1, 2].map(|c| ink[c] * ink[3] + ground[c] * (1.0 - ink[3]));
    let (a, b) = (
        luminance(laid),
        luminance([ground[0], ground[1], ground[2]]),
    );
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// **The sidebar lists every asset, then each kind the project holds, by its
/// plural and its icon**: a kind with no file in the project has no row, and
/// a game's kind with no plural of its own is named after its name.
#[test]
fn the_sidebar_lists_the_kinds_the_project_holds() {
    let panel = browsing(vec![
        file_entry("meshes/crate.obj", "mesh"),
        file_entry("meshes/barrel.obj", "mesh"),
        file_entry("fonts/title.ttf", "font"),
        file_entry("loot/amulet.relic", "relic"),
        file_entry("loot/pole.totem", "totem"),
    ]);

    let rows = panel.kind_rows();

    let labels: Vec<&str> = rows.iter().map(|row| row.label.as_str()).collect();
    assert_eq!(
        labels,
        ["All Assets", "Fonts", "Meshes", "Relics", "Totems"],
        "no row for a kind the project does not hold"
    );
    let kinds_listed: Vec<Option<AssetKind>> = rows.iter().map(|row| row.kind).collect();
    assert_eq!(
        kinds_listed,
        [
            None,
            Some(kinds::FONT),
            Some(kinds::MESH),
            Some(RELIC),
            Some(TOTEM)
        ]
    );
    let icons: Vec<Icon> = rows.iter().skip(1).map(|row| row.icon).collect();
    assert_eq!(icons, [Icon::Pen, Icon::Cube, Icon::Sparkles, Icon::Box]);
}

/// **A kind filter keeps that kind only**: a prefab is no scene, and a
/// scene no prefab; no filter keeps every tile.
#[test]
fn a_kind_filter_keeps_that_kind_only() {
    let mut panel = browsing(vec![
        file_entry("prefabs/crate.kprefab", "prefab"),
        file_entry("scenes/main.kscene", "scene"),
        file_entry("meshes/barrel.obj", "mesh"),
        file_entry("loot/amulet.relic", "relic"),
    ]);

    panel.filter_by_kind(Some(kinds::PREFAB));
    assert_eq!(tile_names(&panel), ["crate.kprefab"]);

    panel.filter_by_kind(Some(kinds::SCENE));
    assert_eq!(tile_names(&panel), ["main.kscene"]);

    panel.filter_by_kind(Some(RELIC));
    assert_eq!(tile_names(&panel), ["amulet.relic"]);

    panel.filter_by_kind(None);
    assert_eq!(
        tile_names(&panel),
        ["crate.kprefab", "main.kscene", "barrel.obj", "amulet.relic"]
    );
}

/// **A tile shows its file's extension, upper-cased**, whatever its kind; a
/// part of a file shows its file's.
#[test]
fn a_tile_shows_its_files_extension() {
    let ship = "models/ship.gltf";
    let panel = browsing(vec![
        file_entry("textures/wood.png", "texture"),
        file_entry("sounds/alarm.wav", "sound"),
        file_entry("meshes/rock.OBJ", "mesh"),
        file_entry(ship, "mesh"),
        part_entry(ship, "material0", "material"),
    ]);

    assert_eq!(
        panel.tile_glyph(file_at(&panel, "textures/wood.png")),
        "PNG"
    );
    assert_eq!(panel.tile_glyph(file_at(&panel, "sounds/alarm.wav")), "WAV");
    assert_eq!(panel.tile_glyph(file_at(&panel, "meshes/rock.OBJ")), "OBJ");
    let file = file_at(&panel, ship);
    assert_eq!(panel.tile_glyph(file), "GLTF");
    let part = panel.parts_of(file)[0];
    assert_eq!(panel.tile_glyph(part), "GLTF", "a part shows its file's");
}

/// **A font has a tile of its own**: the browser paints it with the pen.
#[test]
fn a_font_has_a_tile_of_its_own() {
    let painted = browser_tile_icons(vec![file_entry("fonts/title.ttf", "font")]);

    assert_eq!(painted, [Icon::Pen.glyph()], "the font tile's icon");
}

/// **The filter in effect always has its row**: when a rescan takes away the
/// last asset of the filtered kind, the sidebar still shows which filter
/// hides the grid, or the filter lifts.
#[test]
fn a_filter_on_a_kind_gone_from_the_project_keeps_its_row() {
    let state = Arc::new(Mutex::new(EditorState {
        project_folder: Some("project".to_owned()),
        asset_entries: vec![
            file_entry("meshes/crate.obj", "mesh"),
            file_entry("textures/wood.png", "texture"),
        ],
        asset_epoch: 1,
        ..EditorState::default()
    }));
    let mut panel = AssetBrowserPanel::new(Arc::clone(&state), UiTheme::default());
    panel.rescan_if_needed();
    panel.filter_by_kind(Some(kinds::MESH));

    if let Ok(mut state) = state.lock() {
        state.asset_entries = vec![file_entry("textures/wood.png", "texture")];
        state.asset_epoch = 2;
    }
    panel.rescan_if_needed();

    let rows: Vec<Option<AssetKind>> = panel.kind_rows().iter().map(|row| row.kind).collect();
    assert!(
        rows.contains(&panel.selected_filter),
        "the filter {:?} has no row among {rows:?}, and the grid shows {:?}",
        panel.selected_filter,
        tile_names(&panel)
    );
}

/// **A dragged asset's ghost shows its kind's icon legibly**: the icon stands
/// out from the ghost's body by at least the 3:1 contrast a graphic needs.
#[test]
fn a_dragged_assets_ghost_shows_its_icon_legibly() {
    let panel = browsing(vec![file_entry("meshes/crate.obj", "mesh")]);
    let theme = UiTheme::default();
    let mut painted = Painted::default();

    panel.paint_drag_ghost(
        &mut painted,
        [100.0, 100.0],
        "crate.obj",
        kinds::MESH,
        &theme,
    );

    let icons = painted.overlay_icons();
    let body = *painted
        .overlay_fills()
        .last()
        .expect("the ghost paints its body");
    assert_eq!(
        icons
            .iter()
            .map(|(glyph, _)| glyph.as_str())
            .collect::<Vec<_>>(),
        [Icon::Cube.glyph()],
        "the ghost shows the mesh's icon"
    );
    let ratio = contrast(icons[0].1, body);
    assert!(
        ratio >= 3.0,
        "the ghost's icon has a contrast of {ratio:.2}:1 on its body"
    );
}
