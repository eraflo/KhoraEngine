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

//! **Play, Pause and Stop, as the engine sees them.**
//!
//! Editing, the scene's scripts, physics and sounds are off; Play lays a
//! checkpoint on the scene and switches them on; Stop goes back to it and
//! switches them off; Pause stops the clock and switches nothing. While editing,
//! the clock runs at 1.

use std::sync::{Arc, Mutex};

use khora_sdk::editor_ui::{EditorRequest, MenuAction, Transport};
use khora_sdk::prelude::ecs::*;
use khora_sdk::{CheckpointConfig, EditorState, GameWorld, PlayMode, Runtime};

use super::super::{open_scene_dispatch, process_transport, start_editing};
use crate::project_vfs::ProjectReads;
use crate::tests::editor_frames::{
    ask, assert_nothing_laid, is_restoring, names, play_families, play_mode, EditorFrames, RENDERER,
};

/// An editor opened over `engine`, its world holding one authored entity.
fn editing(engine: &EditorFrames) -> (GameWorld, Arc<Mutex<EditorState>>) {
    start_editing(&engine.runtime);
    let mut world = engine.world();
    let root = world.spawn((Transform::identity(), Name::new("Root")));
    world
        .inner_world_mut()
        .mark_authored(root)
        .expect("authored");
    (world, Arc::new(Mutex::new(EditorState::default())))
}

/// **The editor opens editing**: its setup switches the scene's scripts,
/// physics and sounds off, and nothing else, with the clock at 1.
#[test]
fn setup_switches_the_play_families_off() {
    let engine = EditorFrames::new();

    start_editing(&engine.runtime);

    assert_eq!(engine.off_at_the_boundary(), play_families());
    assert!(
        engine.activation.is_active(RENDERER),
        "the scene still draws"
    );
    assert_eq!(engine.clock_scale(), 1.0, "editing keeps the clock at 1");
}

/// **Play lays a checkpoint, then switches the play families on**, the
/// clock at 1.
#[test]
fn play_lays_a_checkpoint_then_switches_the_play_families_on() {
    let engine = EditorFrames::new();
    let (mut world, state) = editing(&engine);
    assert_eq!(engine.off_at_the_boundary(), play_families());

    ask(&state, EditorRequest::Transport(Transport::Play));
    process_transport(&mut world, &state, &engine.runtime);

    assert_eq!(play_mode(&state), PlayMode::Playing);
    assert_eq!(world.checkpoints(), 1, "what Stop goes back to");
    assert_eq!(state.lock().expect("the editor state").refusal, None);
    assert!(
        engine.off_at_the_boundary().is_empty(),
        "every play family is on"
    );
    assert_eq!(engine.clock_scale(), 1.0);
}

/// **Play is refused when its checkpoint is**: nothing is laid, the families stay
/// off, and the editor's state says why.
#[test]
fn play_is_refused_when_its_checkpoint_is() {
    let mut runtime = Runtime::new();
    runtime.resources.insert(CheckpointConfig { max_laid: 0 });
    let engine = EditorFrames::over(runtime);
    let (mut world, state) = editing(&engine);

    ask(&state, EditorRequest::Transport(Transport::Play));
    process_transport(&mut world, &state, &engine.runtime);

    assert_eq!(play_mode(&state), PlayMode::Editing, "Play is refused");
    let refusal = state.lock().expect("the editor state").refusal.clone();
    assert!(refusal.is_some_and(|why| !why.trim().is_empty()));
    assert_nothing_laid(&world);
    assert_eq!(engine.off_at_the_boundary(), play_families());
}

/// **Stop switches the play families off, then the scene is back**, the clock at
/// 1: the families are off before the world goes back, so no script takes a turn on it.
#[test]
fn stop_switches_the_play_families_off_then_the_scene_is_back() {
    let engine = EditorFrames::new();
    let (mut world, state) = editing(&engine);
    engine.play(&mut world, &state);
    assert!(engine.off_at_the_boundary().is_empty(), "premise");
    world.spawn((Transform::identity(), Name::new("Spawned in play")));

    ask(&state, EditorRequest::Transport(Transport::Stop));
    engine.before(&mut world, &state);

    assert_eq!(play_mode(&state), PlayMode::Editing);
    assert_eq!(engine.clock_scale(), 1.0, "editing keeps the clock at 1");
    assert_eq!(engine.off_at_the_boundary(), play_families());
    assert_eq!(names(&world), ["Root", "Spawned in play"], "not back yet");

    engine.boundary(&mut world);
    assert_eq!(names(&world), ["Root"]);
    engine.settle(&mut world, &state);
    assert_eq!(engine.off_at_the_boundary(), play_families());
}

/// **Pause stops the clock and nothing else**: the play families stay on;
/// Play again resumes the clock without a new checkpoint.
#[test]
fn pause_stops_the_clock_and_switches_nothing() {
    let engine = EditorFrames::new();
    let (mut world, state) = editing(&engine);
    ask(&state, EditorRequest::Transport(Transport::Play));
    process_transport(&mut world, &state, &engine.runtime);
    engine.off_at_the_boundary();
    assert_eq!(world.checkpoints(), 1, "premise");

    ask(&state, EditorRequest::Transport(Transport::Pause));
    process_transport(&mut world, &state, &engine.runtime);

    assert_eq!(play_mode(&state), PlayMode::Paused);
    assert_eq!(engine.clock_scale(), 0.0, "paused: the clock stops");
    assert!(
        engine.off_at_the_boundary().is_empty(),
        "paused, the play families stay on"
    );

    ask(&state, EditorRequest::Transport(Transport::Play));
    process_transport(&mut world, &state, &engine.runtime);
    assert_eq!(play_mode(&state), PlayMode::Playing);
    assert_eq!(engine.clock_scale(), 1.0, "resumed");
    assert_eq!(world.checkpoints(), 1, "the one Play laid");
}

/// **Only the transport is processed before the frame**: another action is
/// left for `update`.
#[test]
fn another_action_is_left_for_update() {
    let engine = EditorFrames::new();
    let (mut world, state) = editing(&engine);

    ask(&state, EditorRequest::Menu(MenuAction::Save));
    process_transport(&mut world, &state, &engine.runtime);

    assert_eq!(
        state.lock().expect("the editor state").requests,
        [EditorRequest::Menu(MenuAction::Save)]
    );
    assert_eq!(play_mode(&state), PlayMode::Editing);
}

// ─── In a restricted project ────────────────────────────────────────────────

/// `engine` serving a project open at `trust`, as the editor's open sets it.
fn at_trust(engine: &mut EditorFrames, trust: khora_sdk::trust::ProjectTrust) {
    engine
        .runtime
        .resources
        .insert(Arc::new(khora_sdk::trust::ProjectTrustState::new(trust)));
}

/// **Play is refused in a restricted project.**
///
/// Nothing of a project the user has not trusted runs. Play leaves the editor
/// editing — no checkpoint, the scene's scripts, physics and sounds still off —
/// and the editor's state says why, for the transport to show.
#[test]
fn play_is_refused_in_a_restricted_project() {
    let mut engine = EditorFrames::new();
    at_trust(&mut engine, khora_sdk::trust::ProjectTrust::Restricted);
    let (mut world, state) = editing(&engine);
    assert_eq!(engine.off_at_the_boundary(), play_families());

    ask(&state, EditorRequest::Transport(Transport::Play));
    process_transport(&mut world, &state, &engine.runtime);

    assert_eq!(play_mode(&state), PlayMode::Editing, "Play is refused");
    {
        let state = state.lock().expect("the editor state");
        assert!(
            state
                .refusal
                .as_deref()
                .is_some_and(|why| !why.trim().is_empty()),
            "the editor's state says why Play was refused: {:?}",
            state.refusal
        );
        assert!(
            state.requests.is_empty(),
            "the refused action is consumed, not asked again every frame"
        );
    }
    assert_nothing_laid(&world);
    assert_eq!(
        engine.off_at_the_boundary(),
        play_families(),
        "the scene's scripts, physics and sounds stay off"
    );
}

/// **Play runs in a trusted project**, refusing nothing: the editor plays,
/// the play families on, and no refusal is said.
#[test]
fn play_runs_in_a_trusted_project() {
    let mut engine = EditorFrames::new();
    at_trust(&mut engine, khora_sdk::trust::ProjectTrust::Trusted);
    let (mut world, state) = editing(&engine);

    ask(&state, EditorRequest::Transport(Transport::Play));
    process_transport(&mut world, &state, &engine.runtime);

    assert_eq!(play_mode(&state), PlayMode::Playing);
    assert_eq!(
        state.lock().expect("the editor state").refusal,
        None,
        "nothing is refused"
    );
    assert!(
        engine.off_at_the_boundary().is_empty(),
        "every play family is on"
    );
}

/// **Build Game is refused in a restricted project, and the editor's state says why.**
///
/// A build runs the project's own code. In a trusted project it is not
/// refused, and no refusal is said.
#[test]
fn build_game_is_refused_in_a_restricted_project() {
    use khora_sdk::trust::ProjectTrust;

    let restricted = Arc::new(Mutex::new(EditorState::default()));
    assert!(
        super::super::build_game_refused(ProjectTrust::Restricted, &restricted),
        "a restricted project does not build"
    );
    assert!(
        restricted
            .lock()
            .expect("the editor state")
            .refusal
            .as_deref()
            .is_some_and(|why| !why.trim().is_empty()),
        "the editor's state says why Build Game was refused"
    );

    let trusted = Arc::new(Mutex::new(EditorState::default()));
    assert!(
        !super::super::build_game_refused(ProjectTrust::Trusted, &trusted),
        "a trusted project builds"
    );
    assert_eq!(trusted.lock().expect("the editor state").refusal, None);
}

/// **A project that becomes restricted while playing runs none of its
/// scripts.**
///
/// The editor plays a trusted project; a restricted one is opened meanwhile —
/// File > Open Project sets the trust of the project open as the open starts,
/// and nothing stops the play. From the next frame on, the scene's scripts are
/// off: what lands of the restricted project, its scripts mounted and its
/// scene, never runs.
#[test]
fn a_project_turned_restricted_during_play_runs_no_script() {
    let mut engine = EditorFrames::new();
    at_trust(&mut engine, khora_sdk::trust::ProjectTrust::Trusted);
    let (mut world, state) = editing(&engine);
    ask(&state, EditorRequest::Transport(Transport::Play));
    process_transport(&mut world, &state, &engine.runtime);
    assert!(
        engine.off_at_the_boundary().is_empty(),
        "the premise: the trusted project plays"
    );

    // A restricted project's open starts: the trust of the project open is
    // set to it.
    engine
        .runtime
        .resources
        .get::<Arc<khora_sdk::trust::ProjectTrustState>>()
        .expect("the trust of the project open")
        .set(khora_sdk::trust::ProjectTrust::Restricted);
    process_transport(&mut world, &state, &engine.runtime);

    assert!(
        engine
            .off_at_the_boundary()
            .contains(&khora_sdk::khora_core::script::SCRIPT),
        "a restricted project's scripts do not run: {:?} off, play mode {:?}",
        engine.off_at_the_boundary(),
        play_mode(&state)
    );
}

/// **A family scoped while editing stays scoped until the transport moves.**
///
/// The families follow the play mode when it changes, not every frame: a
/// sound previewed while editing keeps its scope. Play takes the families
/// back.
#[test]
fn a_family_scoped_while_editing_stays_scoped_until_play() {
    let engine = EditorFrames::new();
    let (mut world, state) = editing(&engine);
    process_transport(&mut world, &state, &engine.runtime);
    engine
        .activation
        .scope(khora_sdk::khora_core::audio::AUDIO, "Preview")
        .expect("audio is a family");

    process_transport(&mut world, &state, &engine.runtime);
    process_transport(&mut world, &state, &engine.runtime);
    engine.activation.settle();
    assert_eq!(
        engine.activation.state(khora_sdk::khora_core::audio::AUDIO),
        khora_sdk::khora_core::agent::activation::State::Scoped("Preview"),
        "the preview's scope is kept"
    );

    ask(&state, EditorRequest::Transport(Transport::Play));
    process_transport(&mut world, &state, &engine.runtime);
    engine.activation.settle();
    assert_eq!(
        engine.activation.state(khora_sdk::khora_core::audio::AUDIO),
        khora_sdk::khora_core::agent::activation::State::On,
        "Play takes the family back"
    );
}

/// **A new scene made while playing switches the play families off.**
///
/// New Scene puts the editor back to editing outside the transport: the next
/// transport pass follows it, the families off and the clock at 1.
#[test]
fn a_new_scene_made_while_playing_switches_the_play_families_off() {
    let engine = EditorFrames::new();
    let (mut world, state) = editing(&engine);
    ask(&state, EditorRequest::Transport(Transport::Play));
    process_transport(&mut world, &state, &engine.runtime);
    assert!(engine.off_at_the_boundary().is_empty(), "playing");

    ask(&state, EditorRequest::Menu(MenuAction::NewScene));
    let history = Arc::new(Mutex::new(crate::commands::CommandHistory::default()));
    super::super::process_menu_actions(
        &mut None,
        &state,
        &history,
        &mut world,
        khora_sdk::trust::ProjectTrust::Trusted,
    );
    process_transport(&mut world, &state, &engine.runtime);

    assert_eq!(play_mode(&state), PlayMode::Editing);
    assert_eq!(engine.off_at_the_boundary(), play_families());
    assert_eq!(engine.clock_scale(), 1.0);
}

/// **Play waits for the scene opening**: asked before it lands, Play is refused and
/// lays nothing; asked once it landed, the scene played, and given back at Stop, is
/// the one opened.
#[test]
fn play_is_refused_while_a_scene_is_opening() {
    let file = std::env::temp_dir().join(format!(
        "khora-editor-play-while-opening-{}.kscene",
        std::process::id()
    ));
    let mut opened = GameWorld::new();
    let entity = opened.spawn((Transform::identity(), Name::new("Opened")));
    (opened.inner_world_mut().mark_authored(entity)).expect("authored");
    crate::tests::scene_files::write_scene(&opened, &file);
    let engine = EditorFrames::new();
    let (mut world, state) = editing(&engine);
    let reads = ProjectReads::default();
    open_scene_dispatch(None, &mut world, &state, &engine.hub(), &reads, &file)
        .expect("the scene is filed");

    ask(&state, EditorRequest::Transport(Transport::Play));
    process_transport(&mut world, &state, &engine.runtime);

    assert_eq!(
        play_mode(&state),
        PlayMode::Editing,
        "Play started on the scene before it opened"
    );
    assert_nothing_laid(&world);

    engine.settle(&mut world, &state);
    let _ = std::fs::remove_file(&file);
    assert_eq!(names(&world), ["Opened"], "the premise: the scene landed");
    assert_eq!(play_mode(&state), PlayMode::Editing, "nor fires later");
    engine.play(&mut world, &state);
    let played = world.iter_entities().next().expect("Opened");
    world.despawn(played);
    engine.press(Transport::Stop, &mut world, &state);

    assert!(!is_restoring(&state));
    assert_eq!(names(&world), ["Opened"], "the scene played is another");
}
