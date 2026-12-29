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

//! **The scenes the editor opens land at a later boundary.**
//!
//! Opening a scene is filed to the engine's scene load hub, prepared off the
//! frame and committed at a frame's boundary; the editor finishes it once its
//! outcome landed. The engine's side of a frame is played by hand, around the
//! editor's own per-frame calls ([`EditorFrames`]).

use std::collections::BTreeSet;
use std::path::PathBuf;

use khora_sdk::editor_ui::EditorRequest;

use super::*;
use crate::tests::editor_frames::EditorFrames;
use crate::tests::scene_loads::{engine_frame, SETTLE_FRAMES};

/// A folder on disk, removed when the test ends.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// **Opening a scene lands its problems after the commit.**
///
/// A scene whose camera's near plane sits at its eye is opened: nothing changes
/// on the frame it is opened. Once it lands, the world is the scene, what the
/// editor selected is forgotten, the file — of no project — is no file a save
/// writes to, and the load's problems name the camera the load brought — a
/// live entity of the new world.
#[test]
fn opening_a_scene_lands_its_problems_after_the_commit() {
    let dir = std::env::temp_dir().join(format!(
        "khora-editor-scene-opened-off-the-frame-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the folder");
    let folder = Folder(dir);
    let path = folder.0.join("broken.kscene");
    {
        let mut authored = GameWorld::new();
        let camera = authored.spawn((
            Transform::identity(),
            GlobalTransform::identity(),
            Camera {
                z_near: 0.0,
                ..Camera::default_perspective()
            },
            Name::new("Main Camera"),
        ));
        authored
            .inner_world_mut()
            .mark_authored(camera)
            .expect("authored");
        crate::tests::scene_files::write_scene(&authored, &path);
    }
    let engine = EditorFrames::new();
    start_editing(&engine.runtime);
    let mut world = engine.world();
    let old = world.spawn((Transform::identity(), Name::new("Old")));
    let state = Arc::new(Mutex::new(EditorState::default()));
    state
        .lock()
        .expect("the editor state")
        .selection
        .insert(old);

    open_scene_dispatch(
        None,
        &mut world,
        &state,
        &engine.hub(),
        &crate::project_vfs::ProjectReads::default(),
        &path,
    );

    assert!(
        world.get_component::<Name>(old).is_some(),
        "nothing lands on the frame it is opened"
    );
    assert!(
        !(state.lock().expect("the editor state").requests.iter())
            .any(|request| matches!(request, EditorRequest::ReportLoadProblems { .. })),
        "no problem before the load lands"
    );

    let mut problems = None;
    for _ in 0..SETTLE_FRAMES {
        engine.frame(&mut world, &state);
        problems = take_load_problems(&state);
        if problems.is_some() {
            break;
        }
    }

    let problems = problems.expect("the load's problems are handed over once it lands");
    assert!(
        !world.inner_world().contains(old),
        "the scene replaced the world"
    );
    let camera_problems: Vec<_> = problems
        .iter()
        .filter(|problem| problem.component.as_deref() == Some("Camera"))
        .collect();
    assert!(
        !camera_problems.is_empty(),
        "the load reports the camera: {problems:#?}"
    );
    for problem in camera_problems {
        let entity = problem
            .entity
            .unwrap_or_else(|| panic!("the camera's problem names no entity: {problem:#?}"));
        assert!(
            world.get_component::<Camera>(entity).is_some(),
            "the problem names the camera the load brought: {problem:#?}"
        );
    }
    let state = state.lock().expect("the editor state");
    assert!(state.selection.is_empty(), "what was selected is forgotten");
    assert_eq!(
        state.current_scene_path, None,
        "a scene opened from a file of no project is saved to it"
    );
}

/// The names of `world`'s entities.
fn names_of(world: &GameWorld) -> BTreeSet<String> {
    world
        .iter_entities()
        .filter_map(|entity| world.get_component::<Name>(entity))
        .map(|name| name.as_str().to_owned())
        .collect()
}

/// **A new scene made while a scene is opening stays the new scene.**
///
/// A scene is opened, and before it lands the user makes a new scene: the later
/// action has the last word — the opening lands nothing over it, and the new
/// scene is not saved under the opened scene's path.
#[test]
fn a_new_scene_made_while_a_scene_opens_is_not_replaced_by_it() {
    let dir = std::env::temp_dir().join(format!(
        "khora-editor-new-scene-while-opening-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the folder");
    let folder = Folder(dir);
    let path = folder.0.join("level.kscene");
    {
        let mut authored = GameWorld::new();
        let door = authored.spawn((Transform::identity(), Name::new("Door")));
        authored
            .inner_world_mut()
            .mark_authored(door)
            .expect("authored");
        crate::tests::scene_files::write_scene(&authored, &path);
    }
    let engine = EditorFrames::new();
    start_editing(&engine.runtime);
    let mut world = engine.world();
    world.spawn((Transform::identity(), Name::new("Old")));
    let state = Arc::new(Mutex::new(EditorState::default()));

    open_scene_dispatch(
        None,
        &mut world,
        &state,
        &engine.hub(),
        &crate::project_vfs::ProjectReads::default(),
        &path,
    );
    super::super::apply_new_scene(&mut world, &state);
    assert!(
        names_of(&world).is_empty(),
        "the premise: a new, empty scene"
    );

    for _ in 0..SETTLE_FRAMES {
        engine.frame(&mut world, &state);
    }

    assert!(
        names_of(&world).is_empty(),
        "the scene opened before the new one replaced it: {:?}",
        names_of(&world)
    );
    assert_eq!(
        state.lock().expect("the editor state").current_scene_path,
        None,
        "the new scene would be saved over the scene opened before it"
    );
}

/// **A new scene made once an open is prepared stays the new scene.**
///
/// The frames run in the editor's order: the transport and the landed loads
/// before the update, the menus in the update, the boundary after. A scene is
/// opened and prepared by the background; the next update makes a new scene;
/// that frame's boundary must not land the opened scene over it.
#[test]
fn a_new_scene_made_after_an_open_was_prepared_is_not_replaced_by_it() {
    let dir = std::env::temp_dir().join(format!(
        "khora-editor-new-scene-after-open-prepared-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the folder");
    let folder = Folder(dir);
    let path = folder.0.join("level.kscene");
    {
        let mut authored = GameWorld::new();
        let door = authored.spawn((Transform::identity(), Name::new("Door")));
        authored
            .inner_world_mut()
            .mark_authored(door)
            .expect("authored");
        crate::tests::scene_files::write_scene(&authored, &path);
    }
    let engine = EditorFrames::new();
    start_editing(&engine.runtime);
    let mut world = engine.world();
    world.spawn((Transform::identity(), Name::new("Old")));
    let state = Arc::new(Mutex::new(EditorState::default()));

    // Frame 1: the update opens the scene; the background prepares it.
    open_scene_dispatch(
        None,
        &mut world,
        &state,
        &engine.hub(),
        &crate::project_vfs::ProjectReads::default(),
        &path,
    );
    engine_frame(&engine.runtime, &mut world);
    // Frame 2: before the update, the landed loads (none yet); the update
    // makes a new scene; then the boundary.
    land_scene_loads(&mut world, &state, &engine.hub());
    super::super::apply_new_scene(&mut world, &state);
    for _ in 0..SETTLE_FRAMES {
        engine_frame(&engine.runtime, &mut world);
        land_scene_loads(&mut world, &state, &engine.hub());
    }

    assert!(
        names_of(&world).is_empty(),
        "the scene opened before the new one replaced it: {:?}",
        names_of(&world)
    );
}
