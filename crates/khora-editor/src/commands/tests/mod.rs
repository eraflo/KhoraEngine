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

//! The editor's commands, run on a world and a project on disk.

mod asset_file_ops;
mod gltf_assets;
mod load_problems;
// Pins writes where file names ignore case.
#[cfg(windows)]
mod material;
mod menu_requests;
mod play_and_stop;
mod play_edits_of_declared_fields;
mod save_problems;
mod scene_changes_during_play;
mod scene_loads;
mod scene_save_as;
mod script_targets_after_stop;
mod stamp;
mod stamp_apply;
mod stamp_apply_of_declared_fields;
mod stamp_newer_than_its_imprints;
mod transport;
mod writes_index_off_the_frame;

use super::*;

/// Plays frames of the engine around the editor's `land_scene_loads` until
/// every scene the editor opened through `runtime`'s hub has landed. Panics
/// when one is still in flight after a bounded number of frames.
fn land_filed_loads(
    runtime: &khora_sdk::Runtime,
    world: &mut GameWorld,
    state: &Arc<Mutex<EditorState>>,
) {
    use crate::tests::scene_loads::{engine_frame, hub, SETTLE_FRAMES};
    let loads = hub(runtime);
    for _ in 0..SETTLE_FRAMES {
        engine_frame(runtime, world);
        land_scene_loads(world, state, &loads);
        if state.lock().expect("the editor state").opening.is_empty() {
            return;
        }
    }
    panic!("the editor's scene loads did not land within {SETTLE_FRAMES} frames");
}

/// Takes the load problems the editor's state asks to report, the last asked, as the app reports them.
fn take_load_problems(
    state: &Arc<Mutex<EditorState>>,
) -> Option<Vec<khora_sdk::khora_core::problems::Problem>> {
    (state.lock().expect("the editor state"))
        .take_requests(|request| match request {
            EditorRequest::ReportLoadProblems { problems } => Ok(problems),
            other => Err(other),
        })
        .pop()
}

/// Takes the save problems the editor's state asks to report, the last asked, as the app reports them.
fn take_save_problems(
    state: &Arc<Mutex<EditorState>>,
) -> Option<Vec<khora_sdk::khora_core::problems::Problem>> {
    (state.lock().expect("the editor state"))
        .take_requests(|request| match request {
            EditorRequest::ReportSaveProblems { problems } => Ok(problems),
            other => Err(other),
        })
        .pop()
}

/// Stop, as the editor presses it, on a `world` no engine runs: done at the call.
fn stop_and_finish(world: &mut GameWorld, state: &Arc<Mutex<EditorState>>) {
    apply_stop(world, state);
    assert!(finish_stop(world, state), "the Stop is not done");
}

/// Opens the scene file at `path`, outside any project, as the editor opens
/// it, played until it has landed.
fn open_and_land(world: &mut GameWorld, state: &Arc<Mutex<EditorState>>, path: &std::path::Path) {
    let runtime = crate::tests::scene_loads::runtime();
    crate::tests::scene_loads::wire(&runtime, world);
    open_scene_dispatch(
        None,
        world,
        state,
        &crate::tests::scene_loads::hub(&runtime),
        &crate::project_vfs::ProjectReads::default(),
        path,
    );
    land_filed_loads(&runtime, world, state);
}

/// Queues `scope` for `entity`, runs the command, and plays the frames in which
/// the imprints of `world` follow the file it wrote.
fn apply_and_follow(
    vfs: &Arc<Mutex<ProjectVfs>>,
    runtime: &khora_sdk::Runtime,
    world: &mut GameWorld,
    entity: EntityId,
    scope: khora_sdk::editor_ui::StampApplyScope,
) {
    apply_to_stamp(vfs, world, entity, scope);
    crate::tests::followed_stamps::hear_writes(vfs);
    crate::tests::followed_stamps::settle(runtime, world);
}

/// Queues `scope` for `entity` and runs the command: the request is drained, and
/// no edit is left for another imprint.
fn apply_to_stamp(
    vfs: &Arc<Mutex<ProjectVfs>>,
    world: &GameWorld,
    entity: EntityId,
    scope: khora_sdk::editor_ui::StampApplyScope,
) {
    let state = Arc::new(Mutex::new(EditorState::default()));
    (state.lock().expect("the editor state"))
        .push_request(EditorRequest::ApplyToStamp { entity, scope });

    apply_queued_imprints(Some(vfs), world, &state);

    // The apply leaves one request of its own: what it reports, as a save does.
    let mut state = state.lock().expect("the editor state");
    assert!(
        !(state.requests.iter())
            .any(|request| matches!(request, EditorRequest::ApplyToStamp { .. })),
        "the request is drained"
    );
    let edits = state.drain_edits();
    assert!(
        edits.is_empty(),
        "the imprints follow the file, not {} edit(s) of the apply",
        edits.len()
    );
}
