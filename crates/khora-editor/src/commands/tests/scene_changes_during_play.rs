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
//! **A scene opened or made while playing ends the play**: what the play did never
//! reaches the scene that comes, nor comes back over it, nor into its file.

use std::path::{Path, PathBuf};

use khora_sdk::editor_ui::{EditorRequest, Transport};
use khora_sdk::MetricsRegistry;

use super::play_and_stop::{author, editing, found};
use super::*;
use crate::project_vfs::ProjectReads;
use crate::tests::editor_frames::{
    ask, assert_nothing_laid, is_restoring, names, play_families, play_mode, EditorFrames,
};
use crate::tests::scene_files::write_scene;

const FORMER: &str = "scenes/former.kscene";
const NEXT: &str = "scenes/next.kscene";
const BROKEN: &str = "scenes/broken.kscene";

/// A project on disk of three scenes, one holding "Former", one "Next" and one that does
/// not read; removed when the test ends.
struct Project {
    root: PathBuf,
    vfs: Arc<Mutex<ProjectVfs>>,
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn project(name: &str) -> Project {
    let root = std::env::temp_dir().join(format!("khora-editor-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let assets = root.join("assets");
    std::fs::create_dir_all(assets.join("scenes")).expect("the scenes folder");
    for (key, name) in [(FORMER, "Former"), (NEXT, "Next")] {
        let mut world = GameWorld::new();
        author(&mut world, name);
        write_scene(&world, &assets.join(key));
    }
    std::fs::write(assets.join(BROKEN), b"no scene").expect("the broken scene");
    let vfs = ProjectVfs::open(root.clone(), Arc::new(MetricsRegistry::new()))
        .expect("the project opens");
    Project {
        root,
        vfs: Arc::new(Mutex::new(vfs)),
    }
}

impl Project {
    fn path(&self, key: &str) -> PathBuf {
        self.root.join("assets").join(key)
    }

    fn bytes(&self, key: &str) -> Vec<u8> {
        std::fs::read(self.path(key)).expect("the scene file reads")
    }

    /// Opens the scene at `path`, as the browser does; returns whether its load is filed.
    fn open(
        &self,
        engine: &EditorFrames,
        world: &mut GameWorld,
        state: &Arc<Mutex<EditorState>>,
        path: &Path,
    ) -> bool {
        let reads = ProjectReads::default();
        open_scene_dispatch(Some(&self.vfs), world, state, &engine.hub(), &reads, path).is_some()
    }

    /// Plays the former scene, opened; "Spawned in play" is in it, and "Former" not.
    fn play_the_former(&self, engine: &EditorFrames) -> (GameWorld, Arc<Mutex<EditorState>>) {
        start_editing(&engine.runtime);
        let mut world = engine.world();
        let state = Arc::new(Mutex::new(EditorState::default()));
        assert!(self.open(engine, &mut world, &state, &self.path(FORMER)));
        engine.settle(&mut world, &state);
        assert_eq!(names(&world), ["Former"], "the premise: it is open");
        engine.play(&mut world, &state);
        let former = world.iter_entities().next().expect("Former");
        world.despawn(former);
        world.spawn((Transform::identity(), Name::new("Spawned in play")));
        (world, state)
    }
}

/// The key of the scene the editor's `state` saves to.
fn saved_to(state: &Arc<Mutex<EditorState>>) -> Option<String> {
    let state = state.lock().expect("the editor state");
    let scene = state.current_scene_path.as_ref();
    scene.map(|scene| scene.key().to_owned())
}

/// **A scene opened while playing stops the play first**, then lands: it is the one
/// edited, saved to its own file, and the former scene's file holds what it held.
#[test]
fn a_scene_opened_while_playing_stops_the_play_first() {
    for stopped in [false, true] {
        let project = project("scene-opened-while-playing");
        let engine = EditorFrames::new();
        let former = project.bytes(FORMER);
        let (mut world, state) = project.play_the_former(&engine);
        if stopped {
            ask(&state, EditorRequest::Transport(Transport::Stop));
            engine.before(&mut world, &state);
        }

        assert!(project.open(&engine, &mut world, &state, &project.path(NEXT)));

        assert_eq!(play_mode(&state), PlayMode::Editing, "the play goes on");
        assert!(is_restoring(&state), "its world is still there");
        engine.settle(&mut world, &state);

        assert_eq!(names(&world), ["Next"], "stopped before: {stopped}");
        assert_eq!(play_mode(&state), PlayMode::Editing);
        assert!(!is_restoring(&state));
        assert_nothing_laid(&world);
        assert_eq!(engine.off_at_the_boundary(), play_families());
        assert_eq!(saved_to(&state).as_deref(), Some(NEXT));

        author(&mut world, "Added");
        apply_save(Some(&project.vfs), &mut world, &state);
        assert_eq!(project.bytes(FORMER), former, "the former scene is lost");
        let mut read = GameWorld::new();
        let alone = Arc::new(Mutex::new(EditorState::default()));
        open_and_land(&mut read, &alone, &project.path(NEXT));
        assert_eq!(names(&read), ["Added", "Next"]);
    }
}

/// **A scene that fails to open leaves the one Play found**, saved to its own file: the
/// play is over, and the failure reported.
#[test]
fn a_scene_that_fails_to_open_while_playing_leaves_the_one_play_found() {
    let project = project("scene-broken-while-playing");
    let engine = EditorFrames::new();
    let mut world = engine.world();
    let state = Arc::new(Mutex::new(EditorState::default()));
    start_editing(&engine.runtime);
    assert!(project.open(&engine, &mut world, &state, &project.path(FORMER)));
    engine.settle(&mut world, &state);
    let edited = author(&mut world, "Not saved");
    let before = found(&world);
    engine.play(&mut world, &state);
    world.despawn(edited);

    assert!(project.open(&engine, &mut world, &state, &project.path(BROKEN)));
    engine.settle(&mut world, &state);

    assert_eq!(found(&world), before);
    assert_eq!(play_mode(&state), PlayMode::Editing);
    assert!(!is_restoring(&state));
    assert_nothing_laid(&world);
    assert_eq!(saved_to(&state).as_deref(), Some(FORMER));
    let problems = take_load_problems(&state).expect("the failure is reported");
    assert_eq!(problems.len(), 1, "{problems:#?}");
}

/// **An open refused leaves the play going**: there is no scene to come, so the play and
/// what Stop goes back to stay.
#[test]
fn an_open_refused_while_playing_leaves_the_play_going() {
    let project = project("scene-refused-while-playing");
    let engine = EditorFrames::new();
    let (mut world, state) = project.play_the_former(&engine);

    let missing = project.path("scenes/missing.kscene");
    assert!(!project.open(&engine, &mut world, &state, &missing));
    engine.settle(&mut world, &state);

    assert_eq!(play_mode(&state), PlayMode::Playing);
    assert_eq!(names(&world), ["Spawned in play"]);
    assert_eq!(world.checkpoints(), 1);
    engine.press(Transport::Stop, &mut world, &state);
    assert_eq!(names(&world), ["Former"], "Stop goes back all the same");
}

/// **A new scene stays empty**, made while playing, over what the game laid, or while a
/// Stop is under way: neither the play nor the former scene comes back over it.
#[test]
fn a_new_scene_while_playing_or_stopping_stays_empty() {
    for (laid, stopping) in [(false, false), (true, false), (false, true), (true, true)] {
        let case = format!("the game laid one: {laid}, stopping: {stopping}");
        let engine = EditorFrames::new();
        let (mut world, state, _) = editing(&engine);
        engine.play(&mut world, &state);
        if laid {
            world.lay_checkpoint().expect("room");
            world.spawn((Transform::identity(), Name::new("Loot")));
        }
        if stopping {
            ask(&state, EditorRequest::Transport(Transport::Stop));
            engine.before(&mut world, &state);
            assert!(is_restoring(&state), "premise, {case}");
        }

        apply_new_scene(&mut world, &state);

        assert_eq!(play_mode(&state), PlayMode::Editing, "{case}");
        assert!(!is_restoring(&state), "{case}");
        assert_nothing_laid(&world);
        for _ in 0..2 {
            assert_eq!(world.iter_entities().count(), 0, "{case}");
            engine.settle(&mut world, &state);
        }
        author(&mut world, "Fresh");
        engine.play(&mut world, &state);
        engine.press(Transport::Stop, &mut world, &state);
        assert_eq!(names(&world), ["Fresh"], "{case}");
    }
}
