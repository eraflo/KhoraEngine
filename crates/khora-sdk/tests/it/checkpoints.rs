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

//! A game's checkpoints as it lays them: through the engine's frames, and in a
//! world no engine runs, where each gesture is done at the call.

use std::sync::Arc;

use khora_sdk::prelude::ecs::{EntityId, Name, Transform};
use khora_sdk::{
    CheckpointConfig, CheckpointHub, CheckpointRefused, EngineApp, EngineCore, GameWorld,
    InputEvent, PhaseProvider, Runtime, WindowConfig,
};

/// A game whose hero takes a step and drops a crumb at every frame.
#[derive(Default)]
struct Walker {
    /// How many checkpoints the app allows, when it says so.
    max_laid: Option<usize>,
}

impl PhaseProvider for Walker {}
impl EngineApp for Walker {
    fn window_config() -> WindowConfig {
        WindowConfig::default()
    }
    fn new() -> Self {
        Self::default()
    }
    fn setup(&mut self, world: &mut GameWorld, _runtime: &Runtime) {
        spawn_hero(world);
    }
    fn update(&mut self, world: &mut GameWorld, _inputs: &[InputEvent]) {
        walk(world);
    }
    fn provide(&self, runtime: &mut Runtime) {
        if let Some(max_laid) = self.max_laid {
            runtime.resources.insert(CheckpointConfig { max_laid });
        }
    }
}

fn spawn_hero(world: &mut GameWorld) {
    world.spawn((Transform::identity(), Name::new("Hero")));
}

/// Returns the entities of `world` called `name`.
fn named(world: &GameWorld, name: &str) -> Vec<EntityId> {
    let is_named = |entity: &EntityId| {
        let known = world.get_component::<Name>(*entity);
        known.is_some_and(|known| known.as_str() == name)
    };
    world.iter_entities().filter(is_named).collect()
}

/// Moves the hero one step on from where it stands, and drops a crumb there.
fn walk(world: &mut GameWorld) {
    let hero = named(world, "Hero")[0];
    world.update_transform(hero, |t| t.translation.x += 1.0);
    world.spawn((Transform::identity(), Name::new("Crumb")));
}

/// Returns how far the hero of `world` stands, and how many crumbs lie there.
fn walked(world: &GameWorld) -> (f32, usize) {
    let hero = named(world, "Hero")[0];
    let at = world.get_transform(hero).expect("placed").translation.x;
    (at, named(world, "Crumb").len())
}

/// Boots an engine running a game that allows `max_laid` checkpoints, or says nothing of it.
fn running(max_laid: Option<usize>) -> EngineCore<Walker> {
    let mut engine = EngineCore::<Walker>::new();
    engine.bootstrap(Walker { max_laid }, Runtime::new());
    engine
}

/// Returns the engine's own world.
fn world(engine: &mut EngineCore<Walker>) -> &mut GameWorld {
    engine
        .game_world_mut()
        .expect("a booted engine runs a world")
}

/// Lays checkpoints in `world` until one is refused, and returns how many were and why.
fn lay_until_refused(world: &mut GameWorld) -> (usize, CheckpointRefused) {
    for laid in 0..100 {
        if let Err(refused) = world.lay_checkpoint() {
            return (laid, refused);
        }
    }
    panic!("a hundred checkpoints are laid");
}

/// **A checkpoint is returned to as many times as asked**, each time at the next frame's
/// boundary, before the game's update of that frame; kept, it is forgotten.
#[test]
fn a_checkpoint_returned_to_twice() {
    let mut engine = running(None);
    for _ in 0..3 {
        engine.tick();
    }
    assert_eq!(world(&mut engine).checkpoints(), 0);
    world(&mut engine).lay_checkpoint().expect("room");
    let hero = named(world(&mut engine), "Hero")[0];

    for _ in 0..2 {
        for _ in 0..4 {
            engine.tick();
        }
        let before = walked(world(&mut engine));
        assert!(before.1 >= 7, "premise: the game went on: {before:?}");
        assert!(world(&mut engine).return_to_checkpoint());
        assert!(world(&mut engine).is_returning());
        assert_eq!(walked(world(&mut engine)), before, "nothing moves yet");

        engine.tick();

        let world = world(&mut engine);
        assert!(!world.is_returning());
        assert_eq!(walked(world), (4.0, 4), "one step from the checkpoint");
        assert_eq!(world.checkpoints(), 1, "it stays laid");
        assert_eq!(named(world, "Hero"), [hero], "the hero was made again");
    }

    engine.tick();
    let world = world(&mut engine);
    assert!(world.keep_checkpoint());
    assert_eq!((walked(world), world.checkpoints()), ((5.0, 5), 0));
    assert!(!world.return_to_checkpoint(), "it is forgotten");
    assert!(!world.keep_checkpoint());
    engine.tick();
    assert_eq!(walked(self::world(&mut engine)), (6.0, 6));
}

/// **A world no engine runs goes back at once**, as many times as asked.
#[test]
fn a_world_no_engine_runs_goes_back_at_once() {
    let mut world = GameWorld::new();
    spawn_hero(&mut world);
    assert!(!world.return_to_checkpoint(), "none is laid");
    assert!(!world.keep_checkpoint(), "none is laid");
    walk(&mut world);
    world.lay_checkpoint().expect("room");

    for _ in 0..2 {
        walk(&mut world);
        walk(&mut world);
        assert!(world.return_to_checkpoint());
        assert!(!world.is_returning());
        assert_eq!((walked(&world), world.checkpoints()), ((1.0, 1), 1));
    }

    walk(&mut world);
    assert!(world.keep_checkpoint());
    assert_eq!((walked(&world), world.checkpoints()), ((2.0, 2), 0));
    assert!(!world.return_to_checkpoint(), "it is forgotten");
}

/// The engine's world lays its checkpoints with the engine's hub.
#[test]
fn the_engines_world_lays_its_checkpoints_with_the_engines_hub() {
    let mut engine = running(None);
    let hub = engine.runtime().resources.get::<Arc<CheckpointHub>>();
    let hub = Arc::clone(hub.expect("the engine installs the hub at boot"));

    world(&mut engine).lay_checkpoint().expect("room");
    assert_eq!(hub.laid(world(&mut engine).inner_world()), 1);
    assert!(world(&mut engine).return_to_checkpoint());
    assert!(hub.is_returning(), "it is filed with another hub");

    engine.tick();
    assert!(!hub.is_returning());
    assert!(hub.keep(world(&mut engine).inner_world_mut()));
    assert_eq!(world(&mut engine).checkpoints(), 0);
}

/// **Past the limit a checkpoint is refused**: eight by default, in an engine's world as
/// in one no engine runs, and what the app provides when it says so.
#[test]
fn past_the_limit_a_checkpoint_is_refused() {
    let too_many = |max| (max, CheckpointRefused::TooMany { max });
    assert_eq!(lay_until_refused(&mut GameWorld::new()), too_many(8));
    for (provided, max) in [(None, 8), (Some(2), 2), (Some(12), 12)] {
        let mut engine = running(provided);
        engine.tick();
        let world = world(&mut engine);
        assert_eq!(lay_until_refused(world), too_many(max));
        assert_eq!(world.checkpoints(), max);
        assert!(world.keep_checkpoint());
        assert_eq!(world.lay_checkpoint(), Ok(()), "there is room again");
    }
}

/// **The checkpoint laid first is read as the world was then**, whatever was walked and laid
/// since, whether an engine runs the world or not; and there is none before nor after.
#[test]
fn the_first_checkpoint_is_the_world_as_it_was_then() {
    let read = |world: &mut GameWorld| {
        assert!(world.first_checkpoint().is_none());
        let then = world.iter_entities().count();
        for _ in 0..2 {
            world.lay_checkpoint().expect("room");
            walk(world);
        }
        assert_eq!(world.iter_entities().count(), then + 2, "premise");

        let first = world.first_checkpoint().expect("laid");
        assert_eq!(first.photo.iter_entities().count(), then);

        world.forget_checkpoints();
        assert!(world.first_checkpoint().is_none());
    };
    let mut alone = GameWorld::new();
    spawn_hero(&mut alone);
    read(&mut alone);

    let mut engine = running(None);
    engine.tick();
    read(world(&mut engine));
}

/// Lays two checkpoints in `world`, walking on after each, files a return and a checkpoint
/// behind it, then forgets them all; asserts the world is as it was walked.
fn forget_after_two(world: &mut GameWorld) {
    for _ in 0..2 {
        world.lay_checkpoint().expect("room");
        walk(world);
    }
    assert!(world.return_to_checkpoint());
    // Done at the call where no engine runs, filed otherwise: go on from there.
    walk(world);
    world.lay_checkpoint().expect("room");
    let before = walked(world);
    assert_eq!(world.checkpoints(), 3, "premise");

    world.forget_checkpoints();

    assert_eq!(walked(world), before);
    assert_eq!(world.checkpoints(), 0);
    assert!(!world.is_returning());
    assert!(!world.return_to_checkpoint(), "none is left");
    assert!(!world.keep_checkpoint(), "none is left");
    assert_eq!(walked(world), before);
}

/// **Forgetting the checkpoints leaves the world as it is**, whether an engine runs it or
/// not: the return filed is never done, and the game goes on from where it is.
#[test]
fn forgetting_the_checkpoints_leaves_the_world_as_it_is() {
    let mut alone = GameWorld::new();
    spawn_hero(&mut alone);
    forget_after_two(&mut alone);

    let mut engine = running(None);
    engine.tick();
    forget_after_two(world(&mut engine));
    let (at, crumbs) = walked(world(&mut engine));
    for step in 1..=3_u8 {
        engine.tick();
        let further = (at + f32::from(step), crumbs + usize::from(step));
        assert_eq!(walked(world(&mut engine)), further);
    }
    assert_eq!(world(&mut engine).checkpoints(), 0);
}
