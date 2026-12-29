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

//! **What a scene load adapted reaches Problems through the editor's own
//! commands.**
//!
//! A load hands its problems over, the next load replaces them, a new scene
//! clears them — and after Play and Stop, a load problem's row still selects the
//! entity it is about.

use std::path::PathBuf;

use khora_sdk::khora_core::problems::{ProblemSource, Problems};

use super::*;
use crate::tests::editor_frames::EditorFrames;
use khora_sdk::editor_ui::Transport;

/// A folder on disk, removed when the test ends.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Hands the load's problems to the engine's list, as the editor app does
/// at the start of each frame.
fn mirror(problems: &Problems, state: &Arc<Mutex<EditorState>>) {
    if let Some(load) = take_load_problems(state) {
        problems.report(ProblemSource::Load, load);
    }
}

/// A fresh folder for the test `name`.
fn folder(name: &str) -> Folder {
    let dir = std::env::temp_dir().join(format!("khora-editor-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the folder");
    Folder(dir)
}

/// Saves, at `path`, a scene with one camera whose near plane is `z_near`.
fn save_camera_scene(path: &std::path::Path, z_near: f32) {
    let mut authored = GameWorld::new();
    let camera = authored.spawn((
        Transform::identity(),
        GlobalTransform::identity(),
        Camera {
            z_near,
            ..Camera::default_perspective()
        },
        Name::new("Main Camera"),
    ));
    authored
        .inner_world_mut()
        .mark_authored(camera)
        .expect("authored");
    crate::tests::scene_files::write_scene(&authored, path);
}

/// A clean scene opened after a broken one clears the broken one's load
/// problems; so does a new scene.
#[test]
fn a_clean_load_or_a_new_scene_clears_the_load_problems() {
    let dir = folder("load-problems-cleared");
    let broken = dir.0.join("broken.kscene");
    let clean = dir.0.join("clean.kscene");
    save_camera_scene(&broken, 0.0);
    save_camera_scene(&clean, 0.1);
    let mut world = GameWorld::new();
    let state = Arc::new(Mutex::new(EditorState::default()));
    let problems = Problems::default();

    open_and_land(&mut world, &state, &broken);
    mirror(&problems, &state);
    assert!(!problems.of_source(&ProblemSource::Load).is_empty());

    open_and_land(&mut world, &state, &clean);
    mirror(&problems, &state);
    assert!(
        problems.of_source(&ProblemSource::Load).is_empty(),
        "the clean scene replaced the list"
    );

    open_and_land(&mut world, &state, &broken);
    mirror(&problems, &state);
    assert!(!problems.of_source(&ProblemSource::Load).is_empty());
    apply_new_scene(&mut world, &state);
    mirror(&problems, &state);
    assert!(
        problems.of_source(&ProblemSource::Load).is_empty(),
        "a new scene has nothing a load adapted"
    );
}

/// **The load's problems still name their entities after Stop**: the camera reported is the
/// one Play found, moved in play or deleted there, and Stop reports nothing else.
#[test]
fn the_load_problems_still_name_their_entities_after_stop() {
    let dir = folder("load-problems-after-stop");
    let path = dir.0.join("broken.kscene");
    // A scene whose camera's near plane sits at its eye.
    save_camera_scene(&path, 0.0);
    let engine = EditorFrames::new();
    let mut world = engine.world();
    let state = Arc::new(Mutex::new(EditorState::default()));
    let problems = Problems::default();
    engine.open(&mut world, &state, &path);
    mirror(&problems, &state);
    let before = problems.of_source(&ProblemSource::Load);
    let camera = (before.iter().find_map(|problem| problem.entity))
        .expect("the premise: the load reports the camera");
    assert!(world.get_component::<Camera>(camera).is_some(), "premise");

    for deleted in [false, true] {
        engine.play(&mut world, &state);
        if deleted {
            world.despawn(camera);
        }
        world.spawn((Transform::identity(), Name::new("Spawned in play")));
        engine.press(Transport::Stop, &mut world, &state);
        mirror(&problems, &state);

        assert_eq!(problems.of_source(&ProblemSource::Load), before);
        let held = state.lock().expect("the editor state");
        assert_eq!(held.load_problems, before);
        assert!(!held.restoring, "the premise: the Stop is done");
        drop(held);
        assert!(
            world.get_component::<Camera>(camera).is_some(),
            "the row selects a dead id (deleted in play: {deleted})"
        );
    }
}
