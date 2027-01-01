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

//! **A play session that starts in the frame's `before_frame` hook starts
//! there for the whole frame.** A tool switches its scripts off in `setup`,
//! as the editor does, and on again — Play — or off — Stop — in
//! `before_frame`, before the engine fixes the frame: the boundary settles
//! the request before the first phase, so the frame's `DataSystem`s, its
//! Flows and its agents all see one state, and the first frame of a session
//! is a resumption for the intake, the flow and the lane alike. A request
//! made later in the frame counts from the next one.
//!
//! The frames are driven in the editor's order: `drain_inputs`, the app's
//! `before_frame` (here, the request), `run_app_update`, the render frame,
//! the scheduler, `run_maintenance`.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::rig::{
    boot, frame, frames, int, mount_landed, registered, resource, spawn_with, switch_scripts,
    until, App, Scratch,
};
use khora_lanes::script::ScriptRuntime;
use khora_sdk::khora_core::agent::gorna::AgentId;
use khora_sdk::khora_core::ecs::entity::EntityId;
use khora_sdk::khora_core::event::Channel;
use khora_sdk::khora_core::script::{ScriptEvent, ScriptValue};
use khora_sdk::{Activation, EngineCore, Runtime};

const SCRIPT: AgentId = khora_sdk::khora_core::script::SCRIPT;

/// Counts the hits it hears.
const HEARING: &str = "event Damaged(int amount);
behavior Guard {
    int hits = 0;
    on Damaged(int amount) { hits += 1; }
}";

/// The same, as a sentry.
const SENTRY: &str = "event Alarmed(int amount);
behavior Sentry {
    int hits = 0;
    on Alarmed(int amount) { hits += 1; }
}";

/// The first version of a counter: it counts in `older`.
const COUNTS_OLD: &str = "behavior Counter {
    int older = 0;
    int newer = 0;
    void Update(float dt) { older += 1; }
}";

/// The same counter, edited: it counts in `newer`.
const COUNTS_NEW: &str = "behavior Counter {
    int older = 0;
    int newer = 0;
    void Update(float dt) { newer += 1; }
}";

/// What the tool asks of its scripts on a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    /// Play: switched on, in `before_frame`.
    Play,
    /// Stop: switched off, in `before_frame`.
    Stop,
    /// Play, asked in `before_agents` — after the boundary fixed the frame.
    PlayLate,
}

/// One frame in the editor's order, the tool asking `ask` of its scripts
/// where the editor would.
fn frame_asking(engine: &mut EngineCore<App>, ask: Ask) {
    let runtime = Arc::clone(engine.runtime());
    let inputs = engine.drain_inputs();
    // The app's `before_frame`.
    match ask {
        Ask::Play => switch_scripts(&runtime, true),
        Ask::Stop => switch_scripts(&runtime, false),
        Ask::PlayLate => {}
    }
    engine.run_app_update(&inputs);
    let presents = engine.begin_render_frame(&runtime);
    // The app's `before_agents`.
    if ask == Ask::PlayLate {
        switch_scripts(&runtime, true);
    }
    engine.run_scheduler(&runtime);
    engine.end_render_frame(presents);
    engine.run_maintenance();
    engine.close_frame();
    std::thread::sleep(Duration::from_millis(10));
}

/// Event `name`, raised by the engine for `target` on its event channel.
fn engine_raises(engine: &EngineCore<App>, target: EntityId, name: &str) {
    engine
        .runtime()
        .resources
        .get::<Channel<ScriptEvent>>()
        .expect("the engine's event channel")
        .send(ScriptEvent::new(target, name).with(ScriptValue::Int(10)));
}

/// What waits for the guards: the scripting world's mail and what the
/// engine's channel still holds.
fn waiting(engine: &EngineCore<App>) -> usize {
    let runtime = engine.runtime();
    let mail = runtime
        .services
        .get::<Arc<Mutex<ScriptRuntime>>>()
        .expect("the scripting world")
        .lock()
        .expect("the scripting world's lock")
        .pending_len();
    let channel = runtime
        .resources
        .get::<Channel<ScriptEvent>>()
        .expect("the engine's event channel")
        .len();
    mail + channel
}

/// **Play asked in `before_frame` plays that whole frame.** The counter's
/// module is installed by the intake, the flow projects it and the lane runs
/// it, all on the frame Play was asked: after that one frame, it has counted
/// once and its count is written back.
#[test]
fn play_asked_in_before_frame_plays_the_whole_frame() {
    let project = Scratch::with_scripts("whole-frame", &[("counter.erg", COUNTS_OLD)]);
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    until(&mut engine, "`Counter` to register", |engine| {
        registered(engine, "Counter")
    });
    let counter = spawn_with(&mut engine, "Counter");
    frames(&mut engine, 3);
    assert_eq!(
        int(&mut engine, counter, "Counter", "older"),
        Some(0),
        "the premise: nothing ran while the scripts were off"
    );

    frame_asking(&mut engine, Ask::Play);

    assert_eq!(
        int(&mut engine, counter, "Counter", "older"),
        Some(1),
        "the frame Play was asked on ran the counter once, and wrote it back"
    );
}

/// **Play asked later in the frame counts from the next one.** Asked in
/// `before_agents`, after the boundary fixed the frame: no agent of that
/// frame runs the scripts — the boundary and the agents agree it is off —
/// and the next frame plays whole.
#[test]
fn play_asked_after_the_boundary_counts_from_the_next_frame() {
    let project = Scratch::with_scripts("late-ask", &[("counter.erg", COUNTS_OLD)]);
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    until(&mut engine, "`Counter` to register", |engine| {
        registered(engine, "Counter")
    });
    let counter = spawn_with(&mut engine, "Counter");
    frames(&mut engine, 3);

    frame_asking(&mut engine, Ask::PlayLate);
    assert_eq!(
        int(&mut engine, counter, "Counter", "older"),
        Some(0),
        "the frame the request came late on stays off"
    );
    assert!(
        !resource::<Arc<Activation>>(engine.runtime()).is_active(SCRIPT),
        "the request is not in force before the next boundary"
    );

    frame(&mut engine);
    assert_eq!(
        int(&mut engine, counter, "Counter", "older"),
        Some(1),
        "the next frame plays whole"
    );
}

/// **What the engine raised for the session that ended is not delivered in
/// the next one.** A hit is raised after the last played frame; Stop: the
/// boundary of a frame the scripts are off drops it. Play again: the guard
/// runs, and the old hit does not reach it.
#[test]
fn the_last_sessions_mail_does_not_reach_the_first_frame_of_the_next() {
    let project = Scratch::with_scripts("old-mail", &[("guard.erg", HEARING)]);
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    until(&mut engine, "`Guard` to register", |engine| {
        registered(engine, "Guard")
    });
    let guard = spawn_with(&mut engine, "Guard");

    // A first session, until the guard has heard one hit.
    frame_asking(&mut engine, Ask::Play);
    frames(&mut engine, 2);
    engine_raises(&engine, guard, "Damaged");
    until(&mut engine, "the guard to hear a hit", |engine| {
        int(engine, guard, "Guard", "hits") == Some(1)
    });

    // A hit raised after the last played frame; Stop.
    engine_raises(&engine, guard, "Damaged");
    frame_asking(&mut engine, Ask::Stop);
    frames(&mut engine, 2);
    assert_eq!(
        waiting(&engine),
        0,
        "the boundary of a frame the scripts are off drops their mail"
    );

    // Play again.
    frame_asking(&mut engine, Ask::Play);
    frames(&mut engine, 9);

    assert_eq!(
        int(&mut engine, guard, "Guard", "hits"),
        Some(1),
        "the last session's hit reached the new session"
    );
}

/// **What the engine raises in the first frame of a new session reaches the
/// next frame.** A session played and stopped; Play: an alarm raised for the
/// sentry after the session's first frame — as a contact of that frame is, at
/// its end — must be heard.
#[test]
fn an_engine_event_of_the_first_frame_of_a_second_session_is_delivered() {
    let project = Scratch::with_scripts("first-frame-event", &[("sentry.erg", SENTRY)]);
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    until(&mut engine, "`Sentry` to register", |engine| {
        registered(engine, "Sentry")
    });
    let sentry = spawn_with(&mut engine, "Sentry");

    // A first session, until the sentry has heard one alarm; then Stop.
    frame_asking(&mut engine, Ask::Play);
    frames(&mut engine, 2);
    engine_raises(&engine, sentry, "Alarmed");
    until(&mut engine, "the sentry to hear an alarm", |engine| {
        int(engine, sentry, "Sentry", "hits") == Some(1)
    });
    frame_asking(&mut engine, Ask::Stop);
    frames(&mut engine, 2);

    // Play: the first frame of the new session raises an alarm.
    frame_asking(&mut engine, Ask::Play);
    engine_raises(&engine, sentry, "Alarmed");

    until(
        &mut engine,
        "the sentry to hear the alarm of the session's first frame",
        |engine| int(engine, sentry, "Sentry", "hits") == Some(2),
    );
}

/// **A module recompiled while the scripts are off is the one the first
/// frame of Play runs** — never the version the author replaced.
#[test]
fn a_module_recompiled_while_editing_runs_from_the_first_frame_of_play() {
    let project = Scratch::with_scripts("edited-while-off", &[("counter.erg", COUNTS_OLD)]);
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    until(&mut engine, "`Counter` to register", |engine| {
        registered(engine, "Counter")
    });
    let counter = spawn_with(&mut engine, "Counter");

    // A first session, until the old version has counted.
    frame_asking(&mut engine, Ask::Play);
    until(&mut engine, "the old version to count", |engine| {
        int(engine, counter, "Counter", "older").is_some_and(|old| old >= 2)
    });
    frame_asking(&mut engine, Ask::Stop);
    frames(&mut engine, 2);
    let old_at_stop = int(&mut engine, counter, "Counter", "older");

    // Edited while the scripts are off: recompiled and handed over, as a
    // save is — the mount lands a few frames later.
    project.write_script("counter.erg", COUNTS_NEW);
    assert_eq!(
        mount_landed(&mut engine, &project.assets()),
        1,
        "the edited module compiled"
    );

    frame_asking(&mut engine, Ask::Play);
    assert_eq!(
        int(&mut engine, counter, "Counter", "newer"),
        Some(1),
        "the first frame of Play ran the new version"
    );
    until(&mut engine, "the new version to count", |engine| {
        int(engine, counter, "Counter", "newer").is_some_and(|new| new >= 2)
    });

    assert_eq!(
        int(&mut engine, counter, "Counter", "older"),
        old_at_stop,
        "a frame of Play ran the version the author replaced"
    );
}

/// **Mail sent to a family while it is off is not delivered.** An event the
/// engine raises for a guard while the scripts are off is dropped at the
/// next boundary that leaves them off: once the tool plays, the guard never
/// hears it.
#[test]
fn mail_sent_to_a_family_while_it_is_off_is_not_delivered() {
    let project = Scratch::with_scripts("mail-while-off", &[("guard.erg", HEARING)]);
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    until(&mut engine, "`Guard` to register", |engine| {
        registered(engine, "Guard")
    });
    let guard = spawn_with(&mut engine, "Guard");

    engine_raises(&engine, guard, "Damaged");
    frames(&mut engine, 2);
    assert_eq!(waiting(&engine), 0, "dropped while the scripts are off");

    frame_asking(&mut engine, Ask::Play);
    frames(&mut engine, 9);

    assert_eq!(
        int(&mut engine, guard, "Guard", "hits"),
        Some(0),
        "the guard heard mail sent while its scripts were off"
    );
}

/// **Mail sent during the last frame the scripts are off does not reach the
/// session that Play starts.** The engine raises a hit for the guard while
/// the scripts are off, after that frame's boundary emptied their mailbox;
/// Play is asked on the next frame. The hit was sent while editing: the
/// first Play must not deliver it, as it must not deliver one sent a frame
/// earlier.
#[test]
fn mail_sent_in_the_last_frame_before_play_is_not_delivered() {
    let project = Scratch::with_scripts("mail-before-play", &[("guard.erg", HEARING)]);
    let mut engine = boot(App::editing(), Runtime::new());
    khora_sdk::scripts::mount(engine.runtime(), &project.assets());
    until(&mut engine, "`Guard` to register", |engine| {
        registered(engine, "Guard")
    });
    let guard = spawn_with(&mut engine, "Guard");
    frames(&mut engine, 2);

    // Raised while the scripts are off, in the frame before Play.
    engine_raises(&engine, guard, "Damaged");
    frame_asking(&mut engine, Ask::Play);
    frames(&mut engine, 9);

    assert_eq!(
        int(&mut engine, guard, "Guard", "hits"),
        Some(0),
        "the guard heard mail sent while its scripts were off"
    );
}
