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
mod play_edits_of_declared_fields;
mod save_problems;
mod scene_loads;
mod scene_save_as;
mod stamp;
mod stamp_apply;
mod stamp_apply_of_declared_fields;
mod stamp_newer_than_its_imprints;
mod transport;
mod writes_index_off_the_frame;

use khora_sdk::prelude::math::Vec3;
use khora_sdk::SceneFile;

use super::*;

/// Plays frames of the engine around the editor's `land_scene_loads` until
/// every load the editor filed through `runtime`'s hub — Stop's restore, an
/// opened scene — has landed. Panics when one is still in flight after a
/// bounded number of frames.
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
        let state = state.lock().expect("the editor state");
        if state.restoring.is_none() && state.opening.is_empty() {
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

/// Stop, as the editor presses it, played until its restore has landed.
fn stop_and_land(world: &mut GameWorld, state: &Arc<Mutex<EditorState>>) {
    let runtime = crate::tests::scene_loads::runtime();
    crate::tests::scene_loads::wire(&runtime, world);
    apply_stop(world, state, &crate::tests::scene_loads::hub(&runtime));
    land_filed_loads(&runtime, world, state);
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

/// What Stop must bring back of an entity: identity, name, translation,
/// parent's identity, whether it is lit.
type Observed = (
    khora_sdk::khora_core::ecs::PersistentId,
    Option<String>,
    Option<Vec3>,
    Option<khora_sdk::khora_core::ecs::PersistentId>,
    bool,
);

/// The authored scene as Stop must restore it, sorted by identity.
fn observed(world: &GameWorld) -> Vec<Observed> {
    let inner = world.inner_world();
    let mut seen: Vec<_> = world
        .iter_entities()
        .map(|e| {
            (
                inner.persistent_id(e).expect("every entity has an id"),
                world
                    .get_component::<Name>(e)
                    .map(|n| n.as_str().to_owned()),
                world.get_component::<Transform>(e).map(|t| t.translation),
                inner
                    .get::<Parent>(e)
                    .and_then(|p| inner.persistent_id(p.0)),
                world.get_component::<Light>(e).is_some(),
            )
        })
        .collect();
    seen.sort_by_key(|(id, ..)| *id);
    seen
}

/// Play snapshots the scene for the fastest load — the snapshot encoding,
/// read back by the same build at Stop — and Stop restores it exactly: the
/// same entities under the same identities, the same values, the hierarchy.
#[test]
fn play_stop_uses_the_snapshot() {
    let mut world = GameWorld::new();
    let root = world.spawn((
        Transform::from_translation(Vec3::new(1.0, 2.0, 3.0)),
        GlobalTransform::identity(),
        Name::new("Root"),
    ));
    let lamp = world.spawn((
        Transform::from_translation(Vec3::new(0.0, 4.0, 0.0)),
        GlobalTransform::identity(),
        Name::new("Lamp"),
        Light::directional(),
    ));
    world.inner_world_mut().set_parent(lamp, Some(root));
    for entity in [root, lamp] {
        world
            .inner_world_mut()
            .mark_authored(entity)
            .expect("authored");
    }
    let before = observed(&world);
    let state = Arc::new(Mutex::new(EditorState::default()));

    apply_play(&mut world, &state);
    let snapshot = state
        .lock()
        .expect("the editor state")
        .scene_snapshot
        .clone()
        .expect("Play keeps a snapshot");
    let file = SceneFile::from_bytes(&snapshot).expect("the snapshot is a scene file");
    let encoding = String::from_utf8_lossy(&file.header.encoding_id)
        .trim_end_matches('\0')
        .to_owned();
    assert_eq!(encoding, "KH_SNAPSHOT_V1", "Play snapshots for FastestLoad");

    // Play rearranges the world; Stop brings the authored one back.
    world.despawn(lamp);
    world.spawn((Transform::identity(), Name::new("Spawned in play")));
    stop_and_land(&mut world, &state);
    assert_eq!(observed(&world), before, "Stop restores the scene exactly");
    assert_eq!(
        state.lock().expect("the editor state").play_mode,
        PlayMode::Editing
    );
}
