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
//! The editor app over an engine whose frames are played by hand, through the app's own hooks.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use khora_sdk::editor_ui::{EditorRequest, EditorState, PropertyEdit, Transport};
use khora_sdk::khora_core::platform::{KhoraWindow, KhoraWindowHandle};
use khora_sdk::khora_data::ecs::World;
use khora_sdk::khora_data::scene::loading::{LoadKind, SceneSource};
use khora_sdk::khora_data::scene::{capture_subtree, write_scene_file, CompactEncoding, NoStamps};
use khora_sdk::prelude::ecs::*;
use khora_sdk::trust::TrustStore;
use khora_sdk::winit::raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};
use khora_sdk::{
    EngineApp, GameWorld, InputEvent, MetricsRegistry, SceneFile, SerializationGoal,
    SerializationService,
};

use crate::app::EditorApp;
use crate::commands::history::EditorCommand;
use crate::project_vfs::ProjectVfs;
use crate::tests::editor_frames::{names, EditorFrames};
use crate::tests::scene_files::write_scene;

/// A window with nothing on screen.
pub(super) struct NoWindow;

impl HasWindowHandle for NoWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}

impl HasDisplayHandle for NoWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}

impl KhoraWindow for NoWindow {
    fn inner_size(&self) -> (u32, u32) {
        (640, 480)
    }

    fn scale_factor(&self) -> f64 {
        1.0
    }

    fn refresh_rate_hz(&self) -> Option<f32> {
        None
    }

    fn request_redraw(&self) {}

    fn clone_handle_arc(&self) -> KhoraWindowHandle {
        unreachable!("nothing renders here")
    }

    fn id(&self) -> u64 {
        0
    }
}

/// The editor app over an engine, editing "Root" alone.
pub(super) struct Editor {
    pub(super) app: EditorApp,
    pub(super) engine: EditorFrames,
    pub(super) world: GameWorld,
    pub(super) root: EntityId,
    /// What the window received since the last frame, given to the next one.
    pub(super) inputs: Vec<InputEvent>,
}

impl Editor {
    pub(super) fn new() -> Self {
        Self::over(EditorFrames::new())
    }

    /// Returns the app over `engine`.
    pub(super) fn over(engine: EditorFrames) -> Self {
        crate::commands::start_editing(&engine.runtime);
        let mut app = <EditorApp as EngineApp>::new();
        // Never the user's own store.
        let store = std::env::temp_dir().join(format!(
            "khora-editor-stop-ends-{}-trust.ron",
            std::process::id()
        ));
        app.trust_store = Some(Arc::new(TrustStore::new(Some(store))));
        app.cache_services(&engine.runtime);
        let mut world = engine.world();
        let root = world.spawn((Transform::identity(), Name::new("Root")));
        (world.inner_world_mut().mark_authored(root)).expect("authored");
        Self {
            app,
            engine,
            world,
            root,
            inputs: Vec::new(),
        }
    }

    /// One frame of the engine around the app's own hooks.
    ///
    /// Its panels are shown first: what is asked of the state meanwhile is asked by them.
    pub(super) fn frame(&mut self) {
        let runtime = &self.engine.runtime;
        let inputs = std::mem::take(&mut self.inputs);
        self.app.before_frame(&mut self.world, runtime, &NoWindow);
        self.engine.boundary(&mut self.world);
        self.app.update(&mut self.world, &inputs);
        self.engine.background();
    }

    /// Asks `transport`, as its button does, then plays the frame.
    pub(super) fn press(&mut self, transport: Transport) {
        self.ask(EditorRequest::Transport(transport));
        self.frame();
    }

    /// Asks `request`, as the panels of the next frame do.
    pub(super) fn ask(&self, request: EditorRequest) {
        self.state().push_request(request);
    }

    /// Types `name` over the root's, as the panels of the next frame do.
    pub(super) fn type_name(&self, name: &str) {
        let edit = PropertyEdit::SetName(self.root, name.to_owned());
        self.state().push_edit(edit);
    }

    pub(super) fn state(&self) -> MutexGuard<'_, EditorState> {
        self.app.editor_state.lock().expect("the editor state")
    }

    /// Files a scene holding nothing, added to the world, as a game does.
    pub(super) fn file_an_empty_scene(&mut self) {
        let empty = SerializationService::new()
            .save_world(
                GameWorld::new().inner_world(),
                SerializationGoal::EditorInterchange,
            )
            .expect("the scene saves");
        let source = SceneSource::Bytes(Arc::from(empty.to_bytes()));
        self.engine.hub().file(
            self.world.inner_world_mut(),
            LoadKind::Add(source),
            Arc::new(NoStamps),
        );
    }

    /// Records an edit in the undo history.
    pub(super) fn record_an_edit(&self) {
        let edit = PropertyEdit::SetName(self.root, "Edited".to_owned());
        let mut history = self.app.command_history.lock().expect("the history");
        history.push(EditorCommand {
            description: "Rename Entity".to_owned(),
            forward: edit.clone(),
            reverse: edit,
        });
    }

    pub(super) fn can_undo(&self) -> bool {
        (self.app.command_history.lock().expect("the history")).can_undo()
    }
}

/// A project folder under the temp folder, removed when dropped.
pub(super) struct ProjectOnDisk {
    pub(super) root: PathBuf,
}

impl Drop for ProjectOnDisk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl ProjectOnDisk {
    /// The stamp [`write_stamp`](Self::write_stamp) writes.
    pub(super) const STAMP: &str = "stamps/crate.kstamp";

    /// Returns an empty project, in a folder named after `test`.
    pub(super) fn new(test: &str) -> Self {
        let folder = format!("khora-editor-{test}-{}", std::process::id());
        let root = std::env::temp_dir().join(folder);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("assets")).expect("the assets folder");
        Self { root }
    }

    /// Returns the path of the asset at `rel`, its folder made.
    pub(super) fn path(&self, rel: &str) -> PathBuf {
        let path = self.root.join("assets").join(rel);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
        path
    }

    /// Writes at `rel` a scene holding `name` alone.
    pub(super) fn write_scene(&self, rel: &str, name: &str) {
        let mut world = GameWorld::new();
        let entity = world.spawn((Transform::identity(), Name::new(name)));
        (world.inner_world_mut().mark_authored(entity)).expect("authored");
        write_scene(&world, &self.path(rel));
    }

    /// Writes [`STAMP`](Self::STAMP), of one entity called "Crate".
    pub(super) fn write_stamp(&self) {
        let mut world = World::new();
        let root = world.spawn((Transform::identity(), Name::new("Crate")));
        world.mark_authored(root).expect("authored");
        let record = capture_subtree(&world, root).expect("the stamp captures");
        let file = write_scene_file(&record, &CompactEncoding).expect("the stamp writes");
        std::fs::write(self.path(Self::STAMP), file.to_bytes()).expect("the stamp is written");
    }

    /// Returns the names in the scene file at `rel`, sorted.
    pub(super) fn names_in(&self, rel: &str) -> Vec<String> {
        let bytes = std::fs::read(self.path(rel)).expect("the scene file reads");
        let file = SceneFile::from_bytes(&bytes).expect("a scene file");
        let mut world = GameWorld::new();
        SerializationService::new()
            .load_world(&file, world.inner_world_mut())
            .expect("the scene loads");
        names(&world)
    }

    /// Returns the files of this project, indexed now.
    pub(super) fn open(&self) -> Arc<Mutex<ProjectVfs>> {
        let vfs = ProjectVfs::open(self.root.clone(), Arc::new(MetricsRegistry::new()));
        Arc::new(Mutex::new(vfs.expect("the project opens")))
    }
}
