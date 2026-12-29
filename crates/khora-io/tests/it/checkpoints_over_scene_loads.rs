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

//! Checkpoints and the scene loads in flight: a return waits for the loads
//! filed before it, and a load under way when a checkpoint was laid is part of
//! that moment, so it lands again each time the world goes back there.

use std::sync::Arc;

use khora_core::event::Channel;
use khora_core::scene::SerializationGoal;
use khora_data::ecs::World;
use khora_data::scene::loading::{LoadKind, LoadTicket, SceneLoadRequest, SceneSource};
use khora_io::serialization::SerializationService;

use super::checkpoints::{engine_with_old, names, spawn};
use super::stamped_project::{bytes, Engine};

/// How a scene is loaded: what lays it, and what the world "Old" was in then holds.
struct Case {
    called: &'static str,
    kind: fn(SceneSource) -> LoadKind,
    /// The names once a scene of "Hero" landed over "Old".
    landed: &'static [&'static str],
}

const CASES: [Case; 2] = [
    Case {
        called: "an add",
        kind: LoadKind::Add,
        landed: &["Hero", "Old"],
    },
    Case {
        called: "a replace",
        kind: LoadKind::Replace,
        landed: &["Hero"],
    },
];

/// Returns the scene of one authored entity called `name`.
pub(super) fn scene_of(name: &str) -> SceneSource {
    let mut world = World::new();
    spawn(&mut world, name);
    let file = SerializationService::new()
        .save_world(&world, SerializationGoal::EditorInterchange)
        .expect("the scene saves");
    bytes(&file)
}

/// Returns whether a scene load is filed and not prepared yet.
fn is_a_load_filed(engine: &Engine) -> bool {
    let requests = engine.runtime.resources.get::<Channel<SceneLoadRequest>>();
    !requests.expect("installed with the hub").is_empty()
}

/// Prepares the loads filed and hands them over: they land at the next boundary.
fn hand_over_loads(engine: &Engine) {
    engine.receive(engine.prepare_loads());
}

/// Asserts the load `ticket` ended once, without an error.
fn assert_landed_once(engine: &Engine, ticket: LoadTicket) {
    engine.assert_landed(ticket);
    let hub = engine.hub();
    assert!(hub.take_outcome(ticket).is_none(), "two outcomes");
    assert!(!hub.is_pending(ticket), "it is still in flight");
}

/// **A return asked while a scene loads waits for it**: the world goes on meanwhile,
/// the load lands and has its outcome, and is undone with the rest.
#[test]
fn a_return_during_a_scene_load_waits_for_it_and_undoes_it() {
    for case in &CASES {
        let (mut engine, checkpoints) = engine_with_old();
        checkpoints.lay(&mut engine.world).expect("room");
        let ticket = engine.file((case.kind)(scene_of("Hero")));
        spawn(&mut engine.world, "Loot");
        assert!(checkpoints.go_back(&mut engine.world));

        engine.on_the_frame();
        assert!(checkpoints.is_returning(), "{}: it waits", case.called);
        assert_eq!(names(&engine.world), ["Loot", "Old"], "{}", case.called);

        hand_over_loads(&engine);
        engine.on_the_frame();
        assert!(!checkpoints.is_returning(), "{}", case.called);
        assert_eq!(names(&engine.world), ["Old"], "{}", case.called);
        assert_landed_once(&engine, ticket);

        engine.settle();
        assert_eq!(names(&engine.world), ["Old"], "{}: once", case.called);
    }
}

/// **A load filed after a return lands after it**, though both come to one boundary,
/// with a load filed before it or none.
#[test]
fn a_load_filed_after_a_return_lands_after_it() {
    for before in [None, Some("Before")] {
        let (mut engine, checkpoints) = engine_with_old();
        checkpoints.lay(&mut engine.world).expect("room");
        let undone = before.map(|name| engine.file(LoadKind::Add(scene_of(name))));
        spawn(&mut engine.world, "Loot");
        assert!(checkpoints.go_back(&mut engine.world));
        let after = engine.file(LoadKind::Add(scene_of("After")));

        hand_over_loads(&engine);
        engine.settle();

        assert_eq!(names(&engine.world), ["After", "Old"], "after {before:?}");
        assert_landed_once(&engine, after);
        if let Some(undone) = undone {
            assert_landed_once(&engine, undone);
        }
    }
}

/// **A load under way when the checkpoint was laid lands again after each return**, and
/// so the world is what it would have become from there.
#[test]
fn a_load_under_way_at_the_lay_lands_again() {
    for case in &CASES {
        let (mut engine, checkpoints) = engine_with_old();
        let ticket = engine.file((case.kind)(scene_of("Hero")));
        checkpoints.lay(&mut engine.world).expect("room");
        engine.settle();
        assert_eq!(names(&engine.world), case.landed, "{}", case.called);

        for _ in 0..2 {
            spawn(&mut engine.world, "Loot");
            assert!(checkpoints.go_back(&mut engine.world));
            engine.on_the_frame();
            assert_eq!(names(&engine.world), ["Old"], "{}", case.called);
            assert!(engine.hub().is_pending(ticket), "{}", case.called);

            engine.settle();
            assert_eq!(names(&engine.world), case.landed, "{}", case.called);
            assert!(!engine.hub().is_pending(ticket), "{}", case.called);
        }
        assert_landed_once(&engine, ticket);
    }
}

/// The outcome of a load that lands again is taken once: taken before the return, it
/// has no second one.
#[test]
fn an_outcome_taken_before_the_return_is_not_given_again() {
    let (mut engine, checkpoints) = engine_with_old();
    let ticket = engine.file(LoadKind::Add(scene_of("Hero")));
    checkpoints.lay(&mut engine.world).expect("room");
    engine.settle();
    assert_landed_once(&engine, ticket);

    assert!(checkpoints.go_back(&mut engine.world));
    engine.settle();

    assert_eq!(names(&engine.world), ["Hero", "Old"], "it landed again");
    assert!(engine.hub().take_outcome(ticket).is_none(), "taken twice");
}

/// **A load in flight again has no outcome**: what it came to the first time was undone, and
/// a game asking for it would go on in a world that does not hold the scene.
#[test]
fn a_load_in_flight_again_has_no_outcome_until_it_lands() {
    let (mut engine, checkpoints) = engine_with_old();
    let ticket = engine.file(LoadKind::Add(scene_of("Hero")));
    checkpoints.lay(&mut engine.world).expect("room");
    engine.settle();

    assert!(checkpoints.go_back(&mut engine.world));
    engine.on_the_frame();
    assert!(engine.hub().is_pending(ticket), "the premise");
    assert_eq!(names(&engine.world), ["Old"], "the premise");
    assert!(engine.hub().take_outcome(ticket).is_none());

    engine.settle();
    assert_landed_once(&engine, ticket);
}

/// **A load withdrawn while in flight again has no outcome**: the world does not hold it.
#[test]
fn a_load_withdrawn_while_in_flight_again_has_no_outcome() {
    let (mut engine, checkpoints) = engine_with_old();
    let ticket = engine.file(LoadKind::Add(scene_of("Hero")));
    checkpoints.lay(&mut engine.world).expect("room");
    engine.settle();
    assert!(checkpoints.go_back(&mut engine.world));
    engine.on_the_frame();

    engine.hub().cancel(ticket);
    engine.settle();

    assert_eq!(names(&engine.world), ["Old"], "it lands nothing");
    assert!(engine.hub().take_outcome(ticket).is_none());
}

/// A return asked before the load under way at the lay landed ends with that load all
/// the same, once.
#[test]
fn a_return_before_the_load_under_way_landed_ends_with_it() {
    for case in &CASES {
        let (mut engine, checkpoints) = engine_with_old();
        let ticket = engine.file((case.kind)(scene_of("Hero")));
        checkpoints.lay(&mut engine.world).expect("room");
        spawn(&mut engine.world, "Loot");
        assert!(checkpoints.go_back(&mut engine.world));

        engine.settle();

        assert!(!checkpoints.is_returning(), "{}", case.called);
        assert_eq!(names(&engine.world), case.landed, "{}", case.called);
        assert_landed_once(&engine, ticket);
    }
}

/// A load that lands again keeps its place: before the loads filed after it, a replace
/// filed behind the return among them.
#[test]
fn a_load_landing_again_lands_before_the_loads_filed_after_it() {
    let (mut engine, checkpoints) = engine_with_old();
    let again = engine.file(LoadKind::Add(scene_of("Hero")));
    checkpoints.lay(&mut engine.world).expect("room");
    engine.settle();
    assert_landed_once(&engine, again);

    assert!(checkpoints.go_back(&mut engine.world));
    let last = engine.file(LoadKind::Replace(scene_of("Next")));
    hand_over_loads(&engine);
    engine.settle();

    assert_eq!(names(&engine.world), ["Next"], "the replace is the last");
    assert_landed_once(&engine, last);
}

/// **A load that failed or was withdrawn does not land again**: nothing is filed for it
/// at the return.
#[test]
fn a_load_that_failed_or_was_withdrawn_does_not_land_again() {
    let (mut engine, checkpoints) = engine_with_old();
    let no_scene = SceneSource::Bytes(Arc::from(&b"not a scene"[..]));
    let failed = engine.file(LoadKind::Add(no_scene));
    let withdrawn = engine.file(LoadKind::Add(scene_of("Hero")));
    checkpoints.lay(&mut engine.world).expect("room");
    engine.hub().cancel(withdrawn);
    engine.settle();
    assert_eq!(names(&engine.world), ["Old"]);

    assert!(checkpoints.go_back(&mut engine.world));
    engine.on_the_frame();
    assert!(!is_a_load_filed(&engine), "a load is filed again");
    engine.settle();

    let hub = engine.hub();
    assert_eq!(names(&engine.world), ["Old"]);
    assert!(!hub.is_pending(failed) && !hub.is_pending(withdrawn));
    assert!(matches!(hub.take_outcome(failed), Some(Err(_))));
    assert!(hub.take_outcome(withdrawn).is_none());
}

/// **A load lands again only where it was under way**: not over a checkpoint laid once
/// it had landed, nor over one laid before it was filed.
#[test]
fn a_load_lands_again_only_over_the_checkpoint_it_was_under_way_at() {
    let (mut engine, checkpoints) = engine_with_old();
    checkpoints
        .lay(&mut engine.world)
        .expect("before it is filed");
    let ticket = engine.file(LoadKind::Add(scene_of("Hero")));
    checkpoints.lay(&mut engine.world).expect("under way");
    engine.settle();
    checkpoints.lay(&mut engine.world).expect("once landed");

    let ends = [["Hero", "Old"].as_slice(), &["Hero", "Old"], &["Old"]];
    for (below, end) in ends.into_iter().enumerate() {
        spawn(&mut engine.world, "Loot");
        assert!(checkpoints.go_back(&mut engine.world));
        engine.on_the_frame();
        let again = engine.hub().is_pending(ticket);
        assert_eq!(again, below == 1, "{below} below the last one");
        engine.settle();
        assert_eq!(names(&engine.world), end, "{below} below the last one");
        assert!(checkpoints.keep(&mut engine.world));
    }
}
