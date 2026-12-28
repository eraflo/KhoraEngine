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

//! A game's checkpoints: laid, gone back to at a frame's boundary, kept. The
//! gestures of one frame end in the order asked, and the engine's frames are
//! played by hand, as the scheduler runs them.

use std::sync::Arc;

use khora_core::agent::gorna::AgentId;
use khora_core::event::{BetweenSessions, Channel, Mailbox, Reader, Supersedes, WhenFull};
use khora_core::math::Vec3;
use khora_core::Runtime;
use khora_data::ecs::{Name, Transform, World};
use khora_io::checkpoints::{
    install_checkpoints, CheckpointConfig, CheckpointHub, CheckpointRefused,
};
use khora_io::scene_loads::install_scene_loading;

use super::stamped_project::{Engine, StampedProject};

/// Spawns an authored entity called `name` in `world`.
pub(super) fn spawn(world: &mut World, name: &str) {
    let entity = world.spawn((Transform::identity(), Name::new(name)));
    world.mark_authored(entity).expect("authored");
}

/// Returns the names in `world`, sorted, one for each entity that has it.
pub(super) fn names(world: &World) -> Vec<String> {
    let mut names: Vec<String> = world
        .iter_entities()
        .filter_map(|entity| world.get::<Name>(entity))
        .map(|name| name.as_str().to_owned())
        .collect();
    names.sort();
    names
}

/// Moves the entity called `name` to `x`.
fn walk(world: &mut World, name: &str, x: f32) {
    let entity = world
        .iter_entities()
        .find(|entity| {
            world
                .get::<Name>(*entity)
                .is_some_and(|n| n.as_str() == name)
        })
        .expect("someone has that name");
    let mut placed = world.get_mut::<Transform>(entity).expect("placed");
    placed.translation = Vec3::new(x, 0.0, 0.0);
}

/// Returns how far along each entity of `world` stands, sorted.
fn places(world: &World) -> Vec<f32> {
    let mut places: Vec<f32> = world
        .query::<&Transform>()
        .map(|placed| placed.translation.x)
        .collect();
    places.sort_by(f32::total_cmp);
    places
}

/// An engine whose world holds "Old" alone, and its checkpoints.
pub(super) fn engine_with_old() -> (Engine, Arc<CheckpointHub>) {
    let mut engine = Engine::over(&StampedProject::new());
    spawn(&mut engine.world, "Old");
    let checkpoints = engine.checkpoints();
    (engine, checkpoints)
}

/// Mail no session outlives, as an engine's event for the scripts is.
#[derive(Debug, Clone, PartialEq)]
struct Word(u32);
impl Supersedes for Word {}

/// Work that waits for its reader, whatever becomes of the world.
#[derive(Debug, Clone, PartialEq)]
struct Errand(u32);
impl Supersedes for Errand {}

/// The family both mailboxes below are read by.
const LISTENER: AgentId = AgentId::new("checkpoints_test_listener");

inventory::submit! {
    Mailbox::of::<Word>(LISTENER, Reader::Take, BetweenSessions::Drop)
}
inventory::submit! {
    Mailbox::of::<Errand>(LISTENER, Reader::Take, BetweenSessions::Hold)
}

/// **Installing the checkpoints replaces nothing installed**, and bounds them by the
/// runtime's own `CheckpointConfig`.
#[test]
fn installing_the_checkpoints_reads_the_config_and_replaces_nothing() {
    let mut runtime = Runtime::new();
    install_scene_loading(&mut runtime);
    runtime.resources.insert(CheckpointConfig { max_laid: 1 });
    install_checkpoints(&mut runtime);
    let hub = runtime.resources.get::<Arc<CheckpointHub>>().cloned();
    let hub = hub.expect("`install_checkpoints` installs the hub");

    install_checkpoints(&mut runtime);
    let held = runtime.resources.get::<Arc<CheckpointHub>>();
    assert!(held.is_some_and(|held| Arc::ptr_eq(held, &hub)));

    let mut world = World::new();
    assert_eq!(hub.lay(&mut world), Ok(()));
    assert_eq!(
        hub.lay(&mut world),
        Err(CheckpointRefused::TooMany { max: 1 })
    );
}

/// **Past the limit a lay is refused**, eight by default, and what is laid stays as it was.
#[test]
fn past_the_limit_a_lay_is_refused() {
    let config = CheckpointConfig::default();
    assert_eq!(config.max_laid, 8);
    let hub = CheckpointHub::new(config, None);
    let mut world = World::new();
    spawn(&mut world, "Old");
    for laid in 1..=8 {
        assert_eq!(hub.lay(&mut world), Ok(()));
        assert_eq!(hub.laid(&world), laid);
    }
    spawn(&mut world, "Loot");

    let refused = hub.lay(&mut world).expect_err("eight are laid");
    assert_eq!(refused, CheckpointRefused::TooMany { max: 8 });
    assert!(refused.to_string().contains('8'), "{refused}");
    assert_eq!(hub.laid(&world), 8);
    assert_eq!(names(&world), ["Loot", "Old"]);

    assert!(hub.go_back(&mut world));
    assert_eq!(names(&world), ["Old"], "the last one laid holds no loot");
    assert!(hub.keep(&mut world));
    assert_eq!(hub.lay(&mut world), Ok(()), "one kept leaves room for one");
}

/// A lower limit forgets none of the checkpoints laid: it refuses the next ones until
/// enough are kept.
#[test]
fn a_lower_limit_keeps_the_checkpoints_laid() {
    let hub = CheckpointHub::new(CheckpointConfig::default(), None);
    let mut world = World::new();
    for name in ["One", "Two", "Three"] {
        hub.lay(&mut world).expect("room");
        spawn(&mut world, name);
    }

    hub.configure(CheckpointConfig { max_laid: 2 });

    assert_eq!(hub.laid(&world), 3);
    let too_many = Err(CheckpointRefused::TooMany { max: 2 });
    assert_eq!(hub.lay(&mut world), too_many);
    for left in [["One", "Two"].as_slice(), &["One"]] {
        assert!(hub.go_back(&mut world));
        assert_eq!(names(&world), left);
        assert!(hub.keep(&mut world));
    }
    assert_eq!(hub.lay(&mut world), Ok(()));
}

/// With no checkpoint laid, going back and keeping file nothing and change nothing.
#[test]
fn without_a_checkpoint_there_is_none_to_go_back_to_nor_to_keep() {
    let (mut engine, checkpoints) = engine_with_old();

    assert!(!checkpoints.go_back(&mut engine.world));
    assert!(!checkpoints.keep(&mut engine.world));

    assert!(!checkpoints.is_returning());
    assert_eq!(checkpoints.laid(&engine.world), 0);
    engine.on_the_frame();
    assert_eq!(names(&engine.world), ["Old"]);
}

/// **A hub no engine runs does every gesture at the call**, any number of times.
#[test]
fn without_loads_every_gesture_is_done_at_the_call() {
    let hub = CheckpointHub::new(CheckpointConfig::default(), None);
    let mut world = World::new();
    spawn(&mut world, "Old");
    hub.lay(&mut world).expect("room");

    for step in [5.0, 9.0] {
        walk(&mut world, "Old", step);
        spawn(&mut world, "Loot");
        assert!(hub.go_back(&mut world));
        assert!(!hub.is_returning());
        assert_eq!(
            (names(&world), places(&world)),
            (vec!["Old".into()], vec![0.0])
        );
        assert_eq!(hub.laid(&world), 1, "a checkpoint gone back to stays laid");
    }

    walk(&mut world, "Old", 7.0);
    assert!(hub.keep(&mut world));
    assert_eq!(places(&world), [7.0], "what was played is kept");
    assert_eq!(hub.laid(&world), 0);
    assert!(!hub.go_back(&mut world), "it is forgotten");
}

/// **A return is done at the next frame's boundary, and not before**; the checkpoint
/// stays laid, for another one.
#[test]
fn a_return_is_done_at_the_next_boundary() {
    let (mut engine, checkpoints) = engine_with_old();
    checkpoints.lay(&mut engine.world).expect("room");

    for step in [5.0, 9.0] {
        walk(&mut engine.world, "Old", step);
        spawn(&mut engine.world, "Loot");
        assert!(checkpoints.go_back(&mut engine.world));
        assert!(checkpoints.is_returning());
        assert_eq!(places(&engine.world), [0.0, step], "nothing moves before");

        engine.on_the_frame();

        assert!(!checkpoints.is_returning());
        assert_eq!(names(&engine.world), ["Old"]);
        assert_eq!(places(&engine.world), [0.0]);
        assert_eq!(checkpoints.laid(&engine.world), 1);
    }
    let returned = engine.world.returned_at();
    engine.on_the_frame();
    assert_eq!(engine.world.returned_at(), returned, "once for each asked");
}

/// **A lay after a return waits for it**: it holds the world the return leads to, not
/// the one it was asked in.
#[test]
fn a_lay_after_a_return_waits_for_it() {
    let (mut engine, checkpoints) = engine_with_old();
    checkpoints.lay(&mut engine.world).expect("room");
    spawn(&mut engine.world, "Undone");

    assert!(checkpoints.go_back(&mut engine.world));
    assert_eq!(checkpoints.lay(&mut engine.world), Ok(()));
    assert_eq!(checkpoints.laid(&engine.world), 2, "what is filed counts");
    engine.on_the_frame();
    assert_eq!(names(&engine.world), ["Old"]);
    assert_eq!(checkpoints.laid(&engine.world), 2);

    spawn(&mut engine.world, "Later");
    assert!(checkpoints.go_back(&mut engine.world));
    engine.on_the_frame();
    assert_eq!(
        names(&engine.world),
        ["Old"],
        "it was laid before the return"
    );
}

/// **A keep after a return waits for it**: what is kept is the world gone back to.
#[test]
fn a_keep_after_a_return_waits_for_it() {
    let (mut engine, checkpoints) = engine_with_old();
    checkpoints.lay(&mut engine.world).expect("room");
    spawn(&mut engine.world, "Undone");

    assert!(checkpoints.go_back(&mut engine.world));
    assert!(checkpoints.keep(&mut engine.world));
    assert_eq!(checkpoints.laid(&engine.world), 0, "what is filed counts");
    assert!(!checkpoints.go_back(&mut engine.world), "none is left");
    assert!(!checkpoints.keep(&mut engine.world), "none is left");

    engine.on_the_frame();
    assert_eq!(names(&engine.world), ["Old"]);
    assert_eq!(checkpoints.laid(&engine.world), 0);
}

/// Two checkpoints gone down in one frame: back to the second, which is kept, then back
/// to the first.
#[test]
fn the_gestures_of_one_frame_end_in_the_order_asked() {
    let (mut engine, checkpoints) = engine_with_old();
    for name in ["First", "Second"] {
        checkpoints.lay(&mut engine.world).expect("room");
        spawn(&mut engine.world, name);
    }

    assert!(checkpoints.go_back(&mut engine.world));
    assert!(checkpoints.keep(&mut engine.world));
    assert!(checkpoints.go_back(&mut engine.world));
    assert!(checkpoints.is_returning());
    engine.on_the_frame();

    assert!(!checkpoints.is_returning());
    assert_eq!(names(&engine.world), ["Old"]);
    assert_eq!(checkpoints.laid(&engine.world), 1);
}

/// The limit counts what is filed: a lay behind a return is refused as at any other
/// time, until a keep behind it makes room.
#[test]
fn the_limit_counts_the_gestures_filed() {
    let (mut engine, checkpoints) = engine_with_old();
    checkpoints.configure(CheckpointConfig { max_laid: 1 });
    checkpoints.lay(&mut engine.world).expect("room");
    assert!(checkpoints.go_back(&mut engine.world));

    let too_many = Err(CheckpointRefused::TooMany { max: 1 });
    assert_eq!(checkpoints.lay(&mut engine.world), too_many);
    assert!(checkpoints.keep(&mut engine.world));
    assert_eq!(checkpoints.lay(&mut engine.world), Ok(()));
    assert_eq!(checkpoints.lay(&mut engine.world), too_many);

    engine.on_the_frame();
    assert_eq!(checkpoints.laid(&engine.world), 1);
}

/// **Mail of the time undone is dropped at the return**, as between two sessions; a
/// frame that goes back to nothing keeps it, and work that waits for its reader stays.
#[test]
fn mail_of_the_time_undone_is_dropped_at_the_return() {
    let (mut engine, checkpoints) = engine_with_old();
    let words = Channel::<Word>::bounded(8, WhenFull::DropOldest);
    let errands = Channel::<Errand>::bounded(8, WhenFull::DropOldest);
    engine.runtime.resources.insert(words.clone());
    engine.runtime.resources.insert(errands.clone());
    checkpoints.lay(&mut engine.world).expect("room");
    words.send(Word(1));
    errands.send(Errand(1));

    engine.on_the_frame();
    assert_eq!(words.len(), 1, "no return is asked for");
    assert!(checkpoints.go_back(&mut engine.world));
    assert_eq!(words.len(), 1, "the world is still the one it was sent in");
    engine.on_the_frame();

    assert!(words.is_empty(), "mail of a world that is gone");
    assert_eq!(errands.drain(), [Errand(1)]);
}
