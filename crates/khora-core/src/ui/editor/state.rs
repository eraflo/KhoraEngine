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

//! Editor state shared between the editor app and its UI panels.
//!
//! The app refreshes [`EditorState`] every frame with a snapshot of the ECS
//! world; panels read it through a shared `Arc<Mutex<EditorState>>`.

use super::{EditorRequest, KeyChange, SceneInProject, SceneOpening};
use crate::asset::{AssetKind, AssetUUID};
use crate::ecs::entity::EntityId;
use std::collections::HashSet;
use std::sync::Arc;

pub use super::inspected::{
    ComponentJson, ComponentOverride, InspectedEntity, InspectedImprint, PropertyEdit,
    StampApplyScope,
};

/// The active gizmo tool in the viewport toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GizmoMode {
    /// Selection / pointer tool.
    #[default]
    Select,
    /// Translation gizmo.
    Move,
    /// Rotation gizmo.
    Rotate,
    /// Scale gizmo.
    Scale,
}

/// The play-mode state of the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlayMode {
    /// Normal editing mode — scene is static.
    #[default]
    Editing,
    /// Game simulation is running.
    Playing,
    /// Game simulation is paused (can resume or stop).
    Paused,
}

/// The active editing workspace, switched via the left "spine" mode bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum EditorMode {
    /// Default 3D viewport workspace.
    #[default]
    Scene,
    /// Dynamic Context Core / agents control workspace.
    ControlPlane,
}

/// A lightweight description of an entity in the scene tree.
///
/// Extracted from the ECS world each frame; it borrows no ECS data.
#[derive(Debug, Clone)]
pub struct SceneNode {
    /// The entity identifier.
    pub entity: EntityId,
    /// Human-readable name (`Name` component, or fallback like "Entity 42").
    pub name: String,
    /// Visual hint about what kind of entity this is.
    pub icon: EntityIcon,
    /// Direct children in the scene hierarchy (from the `Children` component).
    pub children: Vec<SceneNode>,
    /// Number of tags carried by the entity (`Tag` component).
    ///
    /// The scene tree paints a tag glyph next to the row when it is non-zero.
    pub tag_count: usize,
}

/// Icon hint for the scene tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityIcon {
    /// Generic / unknown entity.
    Empty,
    /// Entity has a `Camera` component.
    Camera,
    /// Entity has a `Light` component.
    Light,
    /// Entity has a mesh handle.
    Mesh,
    /// Entity has an `AudioSource` component.
    Audio,
}

/// Shared editor state, refreshed by the editor app each frame.
///
/// Panels read it to display the scene tree, selection and inspector; it
/// owns all its data and borrows nothing from the ECS.
#[derive(Debug, Clone, Default)]
pub struct EditorState {
    /// Root-level scene nodes (entities without a `Parent` component).
    pub scene_roots: Vec<SceneNode>,
    /// Currently selected entity IDs.
    pub selection: HashSet<EntityId>,
    /// Total entity count in the world.
    pub entity_count: usize,
    /// Scene tree search / filter text.
    pub search_filter: String,
    /// Whether the Ctrl key is currently held (for multi-select).
    pub ctrl_held: bool,
    /// What the panels asked of the app, oldest first.
    ///
    /// Each consumer takes its own kinds with [`take_requests`](Self::take_requests).
    pub requests: Vec<EditorRequest>,
    /// Entity currently being renamed (inline text editing).
    pub renaming_entity: Option<EntityId>,
    /// Buffer for the rename text input.
    pub rename_buffer: String,

    // ── Properties Inspector ───────────────────────────
    /// Snapshot of the single-selected entity's components (if any).
    pub inspected: Option<InspectedEntity>,
    /// Pending property edits to apply back to the ECS world.
    pub pending_edits: Vec<PropertyEdit>,

    // ── Console / Status Bar ───────────────────────────
    /// Log entries captured by the editor log sink, shared with it: copied every frame.
    pub log_entries: Vec<Arc<LogEntry>>,
    /// What is wrong with the open project's scripts — compile, registration
    /// and running problems — as the engine's `Problems` lists them.
    pub problems: Vec<crate::problems::Problem>,
    /// The `Problems` generation `problems` was copied at.
    ///
    /// A frame where it has not moved copies nothing.
    pub problems_generation: u64,
    /// The open scene's load problems as they were handed over: what the runtime's `Problems` list as `Load`.
    ///
    /// They leave with the scene.
    pub load_problems: Vec<crate::problems::Problem>,
    /// The problems the components' own checks find in the current world (the `Data` source).
    ///
    /// What the inspector shows under a field. A load's report says what *was*
    /// loaded, and may be fixed since.
    pub data_problems: Vec<crate::problems::Problem>,
    /// Every name the open project's scripts declare, sorted, as Ergon spells them.
    ///
    /// Components, behaviors and systems, as the engine's `ScriptCatalog` lists
    /// them: the names a new declaration would be refused.
    pub declared_names: Vec<String>,
    /// The `ScriptCatalog` declared generation `declared_names` was copied at.
    ///
    /// A frame where it has not moved copies nothing.
    pub declared_names_generation: u64,
    /// Status bar data (FPS, entity count, memory).
    pub status: StatusBarData,
    /// Asset entries for the asset browser (populated from the VFS).
    pub asset_entries: Vec<AssetEntry>,

    // ── Viewport interaction + Gizmo ───────────────────
    /// Whether the 3D viewport is hovered in the current paint pass.
    ///
    /// Set once the viewport image is laid out. Input handling should test
    /// `viewport_screen_rect` against the live cursor instead.
    pub viewport_hovered: bool,
    /// Screen-space rect of the 3D viewport image this frame, `[x, y, w, h]` in physical pixels.
    ///
    /// Pixels are the platform cursor's unit; the viewport render target is
    /// sized from it, and input tests the live cursor against it. `None`
    /// outside Scene mode or before the viewport is laid out.
    pub viewport_screen_rect: Option<[f32; 4]>,
    /// Screen-space rects of what is drawn over the viewport this frame, in the same pixels.
    ///
    /// Its buttons and cards: a press there is theirs, never the scene's.
    pub viewport_covers: Vec<[f32; 4]>,
    /// The active gizmo tool.
    pub gizmo_mode: GizmoMode,
    /// Index of the currently selected asset in the asset browser (if any).
    pub selected_asset: Option<usize>,
    /// Forward-slash path under `<project>/assets/` of the asset selected in the browser.
    ///
    /// When set, the inspector shows the asset's metadata; an entity selection
    /// clears it.
    pub inspected_asset_path: Option<String>,
    /// What the open asset picker filters its entries by, shared by every slot.
    ///
    /// One picker is open at a time.
    pub asset_picker_query: String,
    /// Currently set project folder (used for asset scanning).
    pub project_folder: Option<String>,
    /// Human-readable project name (read from `project.json`).
    pub project_name: Option<String>,
    /// The engine version the project targets, from `project.json::engine_version`.
    ///
    /// Set by the hub at project creation; the status bar and command palette
    /// show it rather than the editor binary's own version.
    pub project_engine_version: Option<String>,
    /// The game's version, read from `project.json::version`.
    ///
    /// `0.1.0` for a project whose file has none.
    pub project_version: Option<String>,

    // ── Play Mode ──────────────────────────────────────
    /// Current play mode (Editing / Playing / Paused).
    pub play_mode: PlayMode,
    /// The play mode the engine's families and clock were last set for; `None` before the first.
    pub followed_play_mode: Option<PlayMode>,
    /// The active camera that renders nothing while playing, and what is wrong with it.
    ///
    /// The viewport says so over the image. `None` when the game's camera
    /// renders or no game runs.
    pub broken_play_camera: Option<(EntityId, String)>,
    /// Whether a Stop is under way: the world is still the play's, so Play and edits wait.
    pub restoring: bool,
    /// The scenes opening off the frame, in the order filed.
    pub opening: Vec<SceneOpening>,
    /// Moves at each scene chosen (new, opened): what waited for one before is void.
    pub scene_choices: u64,

    // ── Project trust ──────────────────────────────────
    /// Why the last asked action was refused, for the interface to say so.
    ///
    /// Play or Build Game in a restricted project; `None` when nothing was.
    pub refusal: Option<String>,
    /// The project whose opening waits for the user's trust decision.
    ///
    /// It was never decided on, and nothing of it is opened until it is.
    pub trust_prompt: Option<std::path::PathBuf>,
    /// Whether the open project is restricted.
    ///
    /// The app mirrors the engine's `ProjectTrustState` into it each frame.
    pub restricted: bool,
    /// The open confirmation of trusting the project, with what trusting changes.
    ///
    /// The restricted bar asks for it through [`EditorRequest::ConfirmTrust`];
    /// the app fills it.
    pub trust_confirm: Option<TrustSummary>,
    /// The project's quarantined files, paths relative to the assets root.
    ///
    /// Mirrored from the run's refusals when the problems' generation moves.
    pub quarantined: Vec<QuarantinedAsset>,

    // ── Scene file path ──────────────────────────────
    /// The file of the open project the open scene is saved to.
    ///
    /// It follows its file through a rename or a move in the asset browser.
    /// `None` for a new scene, a scene opened from a file of no project, once
    /// its file is trashed, or once the project it belongs to is let go: a
    /// save then asks where, as Save As does.
    pub current_scene_path: Option<SceneInProject>,

    // ── Component addition ─────────────────────────────
    /// What "+ Add Component" offers the inspected entity.
    ///
    /// Rust and script-declared components it does not hold, each with its
    /// domain and what declares it. Filled each frame by `extract_inspected`,
    /// so the menu never queries the world itself.
    pub addable_components: Vec<super::declared::AddableComponent>,

    // ── Editor workspace ───────────────────────────────
    /// Currently active editing workspace (scene / control plane / …).
    pub active_mode: EditorMode,
    /// Whether the command palette modal is open.
    pub command_palette_open: bool,
    /// Inspector card expand/collapse state, keyed by stable card id.
    ///
    /// The editor's inspector keys a card `"<entity_index>.<generation>::<title>"`,
    /// so cards of two entities never share a state, nor a recycled slot its
    /// former entity's.
    pub inspector_card_open: std::collections::HashMap<String, bool>,
    /// Current git branch name, read from the project folder's `.git/HEAD`.
    ///
    /// `None` if the project is not a git repository or the file is unreadable.
    pub current_git_branch: Option<String>,
    /// Entities the scene tree dims, kept by the UI only.
    ///
    /// Nothing in the editor fills it yet: there is no control to hide an
    /// entity, and picking, the gizmos and rendering ignore it.
    pub hidden_entities: HashSet<EntityId>,

    // ── Asset explorer ─────────────────────────────────
    /// Every directory under `assets/` (forward-slash, relative), empty ones
    /// too, refreshed with `asset_entries`.
    pub asset_dirs: Vec<String>,
    /// Bumped whenever `asset_entries`/`asset_dirs` change: the asset browser
    /// rescans its cache then, a file modified in place included.
    pub asset_epoch: u64,
    /// The reindex the hot-reload pump filed, not landed yet.
    ///
    /// The entries, dirs and epoch are refreshed once its outcome is read.
    pub reindexing: Option<crate::asset::IndexTicket>,
    /// What the file operations did to the keys under `assets/`, oldest first, for the holders of a key this state does not hold.
    ///
    /// The asset browser takes them as it draws and follows them with its
    /// shown folder. Emptied as the project is let go.
    pub key_changes: Vec<KeyChange>,
}

impl EditorState {
    /// Returns `true` if the entity is currently selected.
    pub fn is_selected(&self, entity: EntityId) -> bool {
        self.selection.contains(&entity)
    }

    /// Returns whether a press at `(x, y)`, in physical pixels, is the scene's: inside the viewport, on none of its covers.
    pub fn viewport_takes(&self, x: f32, y: f32) -> bool {
        let holds =
            |[left, top, w, h]: [f32; 4]| x >= left && x < left + w && y >= top && y < top + h;
        let covers = self.viewport_covers.iter();
        self.viewport_screen_rect.is_some_and(holds) && !covers.copied().any(holds)
    }

    /// Selects `entity` alone, clearing the previous selection.
    pub fn select(&mut self, entity: EntityId) {
        self.selection.clear();
        self.selection.insert(entity);
    }

    /// Toggles `entity` in the selection (Ctrl+click).
    pub fn toggle_select(&mut self, entity: EntityId) {
        if !self.selection.remove(&entity) {
            self.selection.insert(entity);
        }
    }

    /// Clears the selection.
    pub fn clear_selection(&mut self) {
        self.selection.clear();
    }

    /// Drops every piece of state that names an [`EntityId`].
    ///
    /// Call it whenever the world is replaced wholesale (new scene, scene load).
    /// Entity slots are recycled, so an old id can name another entity:
    /// a surviving selection would make `Delete` act on it. Card state, keyed
    /// by entity, is cleared too.
    pub fn clear_entity_references(&mut self) {
        self.selection.clear();
        self.inspected = None;
        self.hidden_entities.clear();
        self.renaming_entity = None;
        self.rename_buffer.clear();
        self.inspector_card_open.clear();
        self.scene_roots.clear();
        self.entity_count = 0;
    }

    /// Drops what names an [`EntityId`] that `is_alive` refuses, and keeps the rest.
    ///
    /// The selection, the hidden entities, the inspector's cards and the renaming keep
    /// the entities alive. The inspected entity and the scene tree are emptied, to be
    /// read again: call it once the world went back to an earlier moment.
    pub fn forget_entities_gone(&mut self, is_alive: impl Fn(EntityId) -> bool) {
        self.selection.retain(|entity| is_alive(*entity));
        self.hidden_entities.retain(|entity| is_alive(*entity));
        self.inspector_card_open
            .retain(|card, _| entity_of_card(card).is_some_and(&is_alive));
        if !self.renaming_entity.is_some_and(&is_alive) {
            self.renaming_entity = None;
            self.rename_buffer.clear();
        }
        self.inspected = None;
        self.scene_roots.clear();
        self.entity_count = 0;
    }

    /// Returns the single selected entity, if exactly one is selected.
    pub fn single_selected(&self) -> Option<EntityId> {
        if self.selection.len() == 1 {
            self.selection.iter().next().copied()
        } else {
            None
        }
    }

    /// Queues a property edit to apply back to the ECS world next frame.
    pub fn push_edit(&mut self, edit: PropertyEdit) {
        self.pending_edits.push(edit);
    }

    /// Takes all pending edits, for the app to apply.
    pub fn drain_edits(&mut self) -> Vec<PropertyEdit> {
        std::mem::take(&mut self.pending_edits)
    }

    /// Queues `request` after those already asked.
    pub fn push_request(&mut self, request: EditorRequest) {
        self.requests.push(request);
    }

    /// Takes the requests `take` accepts, oldest first, and leaves the others queued in order.
    ///
    /// `take` returns `Ok` with what it keeps of a request it handles, and
    /// gives any other back as `Err`.
    pub fn take_requests<T>(
        &mut self,
        mut take: impl FnMut(EditorRequest) -> Result<T, EditorRequest>,
    ) -> Vec<T> {
        let mut taken = Vec::new();
        if self.requests.is_empty() {
            return taken;
        }
        let queued = std::mem::take(&mut self.requests);
        for request in queued {
            match take(request) {
                Ok(kept) => taken.push(kept),
                Err(left) => self.requests.push(left),
            }
        }
        taken
    }
}

// ════════════════════════════════════════════════════════
//  Console / Status Bar types
// ════════════════════════════════════════════════════════

/// A captured log entry for the console panel.
#[derive(Debug, Clone)]
#[allow(missing_docs)]
pub struct LogEntry {
    pub level: LogLevel,
    pub message: String,
    pub target: String,
    /// Wall-clock time the entry was captured, as `HH:MM:SS`.
    ///
    /// Formatted once at capture, keeping the console's paint path free of formatting.
    pub time: String,
}

/// Log severity matching `log::Level`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

/// Status bar data displayed at the bottom of the editor.
///
/// Refreshed each frame by the editor app; a field nothing reports stays at 0,
/// but the frame time aimed for: 60 frames a second.
#[derive(Debug, Clone)]
#[allow(missing_docs)]
pub struct StatusBarData {
    pub fps: f32,
    pub frame_time_ms: f32,
    /// The frame time the DCC aims for, in ms.
    pub frame_target_ms: f32,
    pub entity_count: usize,
    pub memory_used_mb: f32,
    /// Approximate VRAM use in MB. 0 if not reported.
    pub vram_mb: f32,
    /// CPU load (0.0–1.0) as reported by `HardwareReport`.
    pub cpu_load: f32,
    /// GPU load (0.0–1.0) as the DCC reads it; `None` while nothing measured it.
    pub gpu_load: Option<f32>,
}

impl Default for StatusBarData {
    fn default() -> Self {
        Self {
            fps: 0.0,
            frame_time_ms: 0.0,
            frame_target_ms: 1_000.0 / 60.0,
            entity_count: 0,
            memory_used_mb: 0.0,
            vram_mb: 0.0,
            cpu_load: 0.0,
            gpu_load: None,
        }
    }
}

// ════════════════════════════════════════════════════════
//  Asset Browser types
// ════════════════════════════════════════════════════════

/// A lightweight description of an asset for the asset browser panel.
#[derive(Debug, Clone)]
pub struct AssetEntry {
    /// Human-readable file/asset name.
    pub name: String,
    /// The asset's kind.
    pub kind: AssetKind,
    /// Source path (for display purposes).
    pub source_path: String,
    /// The asset's identity, as the index resolved it through the project's
    /// identity registry — what a reference to it stores.
    pub uuid: AssetUUID,
    /// The file holding this asset when it is a sub-asset, such as a glTF's mesh.
    ///
    /// Its `name` is then its label inside the file and its `source_path` the
    /// file's. `None` for a file of its own.
    pub container: Option<AssetUUID>,
}

// ════════════════════════════════════════════════════════
//  Project trust types
// ════════════════════════════════════════════════════════

/// What trusting the project open changes, for its confirmation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustSummary {
    /// How many scripts it runs: the `.erg` files under `assets/scripts`.
    pub scripts: usize,
    /// The shader modules its overlays replace, by their logical names
    /// (`khora::lighting`): the `.wgsl` files under `assets/shaders`.
    pub overlays: Vec<String>,
    /// Whether Build Game compiles its code: it has a `Cargo.toml`.
    pub builds_code: bool,
    /// How many of its files were refused at the restricted limits for their
    /// size, and are read again once it is trusted.
    pub refused_for_size: usize,
}

/// A quarantined asset, as the asset browser and its details pane show it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuarantinedAsset {
    /// Its forward-slash path under `assets/`.
    pub rel_path: String,
    /// Why it was refused.
    pub reason: String,
    /// What to do about it.
    pub remedy: String,
    /// What refused it: `file guard`, `type check`, `decoder` or `pack`.
    pub refused_by: String,
    /// The trust it was read at: `trusted project`, `restricted project`,
    /// `downloaded file`, `engine` or `save`.
    pub read_as: String,
    /// What it is held by: `blake3 xxxx…xxxx` for its content, `size and
    /// date` for its stamp.
    pub content: String,
}

/// Returns the entity an inspector card's id names, `"<index>.<generation>::<title>"`.
fn entity_of_card(card: &str) -> Option<EntityId> {
    let (entity, _title) = card.split_once("::")?;
    let (index, generation) = entity.split_once('.')?;
    Some(EntityId {
        index: index.parse().ok()?,
        generation: generation.parse().ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::{EditorState, EntityIcon, SceneNode};
    use crate::ecs::entity::EntityId;
    use crate::ui::editor::{EditorRequest, InspectedEntity, MenuAction, SpawnShape, Transport};

    fn menu(request: EditorRequest) -> Result<MenuAction, EditorRequest> {
        match request {
            EditorRequest::Menu(action) => Ok(action),
            other => Err(other),
        }
    }

    /// A press on a cover is the cover's, its first pixel included; around it, the scene's.
    #[test]
    fn a_press_on_a_cover_of_the_viewport_is_not_the_scenes() {
        let mut state = EditorState::default();
        assert!(!state.viewport_takes(50.0, 50.0), "no viewport is shown");
        state.viewport_screen_rect = Some([10.0, 10.0, 100.0, 100.0]);
        state.viewport_covers = vec![[20.0, 20.0, 10.0, 10.0], [60.0, 60.0, 5.0, 5.0]];

        for (x, y) in [(20.0, 20.0), (29.0, 25.0), (62.0, 62.0)] {
            assert!(!state.viewport_takes(x, y), "({x}, {y}) is on a cover");
        }
        for (x, y) in [(10.0, 10.0), (30.0, 25.0), (50.0, 50.0)] {
            assert!(state.viewport_takes(x, y), "({x}, {y}) is the scene's");
        }
        assert!(!state.viewport_takes(110.0, 50.0), "outside");
    }

    /// Two requests asked in one frame are both kept: neither overwrites the other.
    #[test]
    fn two_requests_in_one_frame_are_both_kept() {
        let mut state = EditorState::default();
        state.push_request(EditorRequest::Menu(MenuAction::SpawnEmpty));
        state.push_request(EditorRequest::Menu(MenuAction::Delete));

        assert_eq!(
            state.take_requests(menu),
            [MenuAction::SpawnEmpty, MenuAction::Delete]
        );
        assert!(state.requests.is_empty());
    }

    /// A consumer takes its own kinds, oldest first, and leaves the others in their order.
    #[test]
    fn taking_one_kind_leaves_the_others_in_order() {
        let mut state = EditorState::default();
        state.push_request(EditorRequest::Transport(Transport::Play));
        state.push_request(EditorRequest::Menu(MenuAction::Save));
        state.push_request(EditorRequest::Spawn(SpawnShape::Cube));
        state.push_request(EditorRequest::Menu(MenuAction::About));
        state.push_request(EditorRequest::ToggleWireframe);

        assert_eq!(
            state.take_requests(menu),
            [MenuAction::Save, MenuAction::About]
        );
        assert_eq!(
            state.requests,
            [
                EditorRequest::Transport(Transport::Play),
                EditorRequest::Spawn(SpawnShape::Cube),
                EditorRequest::ToggleWireframe,
            ]
        );
    }

    /// Nothing queued, nothing taken.
    #[test]
    fn an_empty_queue_gives_nothing() {
        let mut state = EditorState::default();
        assert!(state.take_requests(menu).is_empty());
        assert!(state.requests.is_empty());
    }

    fn entity(index: u32, generation: u32) -> EntityId {
        EntityId { index, generation }
    }

    /// A state naming `entities` wherever it can name several, and inspecting the first.
    fn naming(entities: &[EntityId]) -> EditorState {
        let cards = entities.iter().map(|entity| {
            let card = format!("{}.{}::Transform", entity.index, entity.generation);
            (card, false)
        });
        EditorState {
            selection: entities.iter().copied().collect(),
            hidden_entities: entities.iter().copied().collect(),
            inspector_card_open: cards.collect(),
            inspected: Some(InspectedEntity {
                entity: entities[0],
                name: "First".to_owned(),
                components_json: Vec::new(),
                stamp: None,
                declared: Vec::new(),
            }),
            scene_roots: vec![SceneNode {
                entity: entities[0],
                name: "First".to_owned(),
                icon: EntityIcon::Empty,
                children: Vec::new(),
                tag_count: 0,
            }],
            ..EditorState::default()
        }
    }

    /// **What names an entity alive stays, what names one gone goes**: a slot used again
    /// names another entity, and an index that begins as another's is another entity's.
    #[test]
    fn forget_entities_gone_keeps_what_is_alive() {
        let alive = [entity(1, 0), entity(3, 2)];
        let gone = [entity(2, 0), entity(3, 1), entity(11, 0)];
        let mut state = naming(&[alive.as_slice(), &gone].concat());

        state.forget_entities_gone(|entity| alive.contains(&entity));

        assert_eq!(state.selection, alive.into());
        assert_eq!(state.hidden_entities, alive.into());
        let mut cards: Vec<_> = state.inspector_card_open.into_iter().collect();
        cards.sort();
        let kept = ["1.0::Transform", "3.2::Transform"].map(|card| (card.to_owned(), false));
        assert_eq!(cards, kept, "each as it was, folded");
    }

    /// The renaming goes on for an entity alive; for one gone, its text goes too.
    #[test]
    fn forgetting_the_entities_gone_ends_the_renaming_of_one_of_them() {
        let named = entity(4, 1);
        for (is_alive, renaming, text) in [(true, Some(named), "Lam"), (false, None, "")] {
            let mut state = EditorState {
                renaming_entity: Some(named),
                rename_buffer: "Lam".to_owned(),
                ..EditorState::default()
            };

            state.forget_entities_gone(|_| is_alive);

            assert_eq!(state.renaming_entity, renaming);
            assert_eq!(state.rename_buffer, text);
        }
    }

    /// The inspected entity and the tree are read again, alive or not: what they show is
    /// the world before.
    #[test]
    fn forgetting_the_entities_gone_has_the_inspector_and_the_tree_read_again() {
        for is_alive in [true, false] {
            let mut state = naming(&[entity(1, 0)]);

            state.forget_entities_gone(|_| is_alive);

            assert!(state.inspected.is_none(), "alive: {is_alive}");
            assert!(state.scene_roots.is_empty(), "alive: {is_alive}");
        }
    }
}
