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

//! The checkpoints of a world forgotten, as it becomes another level: it stays as it is,
//! nothing brings a former moment back, and what they kept is let go.

use khora_core::ecs::entity::EntityId;
use khora_data::ecs::{Name, World};
use khora_data::scene::loading::LoadKind;
use khora_io::checkpoints::{CheckpointConfig, CheckpointHub, CheckpointRefused};

use super::checkpoints::{engine_with_old, names, spawn};
use super::checkpoints_over_scene_loads::scene_of;

/// Returns the entity called "Old" of `world`.
fn old(world: &World) -> EntityId {
    let is_old = |entity: &EntityId| {
        let name = world.get::<Name>(*entity);
        name.is_some_and(|name| name.as_str() == "Old")
    };
    world.iter_entities().find(is_old).expect("Old is there")
}

/// **Forgetting the checkpoints leaves the world as it is**: a return that waits for a
/// load is never done, nor what was asked behind it, and the load lands all the same.
#[test]
fn forgetting_the_checkpoints_leaves_the_world_as_it_is() {
    let (mut engine, checkpoints) = engine_with_old();
    for name in ["First", "Second"] {
        checkpoints.lay(&mut engine.world).expect("room");
        spawn(&mut engine.world, name);
    }
    let ticket = engine.file(LoadKind::Add(scene_of("Hero")));
    assert!(checkpoints.go_back(&mut engine.world));
    checkpoints.lay(&mut engine.world).expect("room");
    engine.on_the_frame();
    assert!(checkpoints.is_returning(), "premise: it waits for the load");
    assert_eq!(checkpoints.laid(&engine.world), 3, "premise");

    checkpoints.forget_all(&mut engine.world);

    let played = ["First", "Old", "Second"];
    assert_eq!(names(&engine.world), played);
    assert_eq!(checkpoints.laid(&engine.world), 0);
    assert_eq!(engine.world.laid_sheets().count(), 0);
    assert!(!checkpoints.is_returning());
    assert!(!checkpoints.go_back(&mut engine.world), "none is left");
    assert!(!checkpoints.keep(&mut engine.world), "none is left");

    let returned = engine.world.returned_at();
    engine.settle();
    let landed = ["First", "Hero", "Old", "Second"];
    assert_eq!(names(&engine.world), landed);
    assert_eq!(engine.world.returned_at(), returned, "nothing came back");
    assert_eq!(checkpoints.laid(&engine.world), 0);
    engine.assert_landed(ticket);
}

/// **An id freed is free again**: no checkpoint holds the entity any more, so its slot
/// is given to the next one, under another generation.
#[test]
fn an_id_freed_under_a_checkpoint_is_free_again_once_it_is_forgotten() {
    let (mut engine, checkpoints) = engine_with_old();
    for _ in 0..2 {
        checkpoints.lay(&mut engine.world).expect("room");
    }
    let gone = old(&engine.world);
    assert!(engine.world.despawn(gone));
    let held = engine.world.spawn(Name::new("Held"));
    assert_ne!(held.index, gone.index, "premise: the checkpoints hold it");
    assert!(checkpoints.go_back(&mut engine.world));

    checkpoints.forget_all(&mut engine.world);

    let next = engine.world.spawn(Name::new("Next"));
    assert_eq!(next.index, gone.index);
    assert_ne!(next.generation, gone.generation);
    engine.on_the_frame();
    assert_eq!(names(&engine.world), ["Held", "Next"]);
}

/// **A checkpoint laid since is a first one**: there is room for it, it leads to where it
/// was laid, and a load under way at one forgotten does not land again.
#[test]
fn a_checkpoint_laid_once_the_others_are_forgotten_is_a_first_one() {
    let (mut engine, checkpoints) = engine_with_old();
    checkpoints.configure(CheckpointConfig { max_laid: 1 });
    let ticket = engine.file(LoadKind::Add(scene_of("Hero")));
    checkpoints.lay(&mut engine.world).expect("room");
    engine.settle();
    engine.assert_landed(ticket);
    assert!(checkpoints.go_back(&mut engine.world));
    let too_many = Err(CheckpointRefused::TooMany { max: 1 });
    assert_eq!(checkpoints.lay(&mut engine.world), too_many, "premise");

    checkpoints.forget_all(&mut engine.world);
    assert_eq!(checkpoints.lay(&mut engine.world), Ok(()));
    spawn(&mut engine.world, "Loot");
    assert!(checkpoints.go_back(&mut engine.world));
    engine.on_the_frame();

    assert!(!engine.hub().is_pending(ticket), "it is in flight again");
    engine.settle();
    assert_eq!(names(&engine.world), ["Hero", "Old"]);
    assert_eq!(checkpoints.laid(&engine.world), 1);
}

/// A hub no engine runs forgets its checkpoints too, and one with none laid nothing.
#[test]
fn without_loads_the_checkpoints_are_forgotten_too() {
    let hub = CheckpointHub::new(CheckpointConfig::default(), None);
    let mut world = World::new();
    spawn(&mut world, "Old");
    hub.forget_all(&mut world);
    assert_eq!(names(&world), ["Old"]);
    for name in ["First", "Second"] {
        hub.lay(&mut world).expect("room");
        spawn(&mut world, name);
    }

    hub.forget_all(&mut world);

    assert_eq!(names(&world), ["First", "Old", "Second"]);
    assert_eq!(hub.laid(&world), 0);
    assert!(!hub.go_back(&mut world), "none is left");
    assert_eq!(names(&world), ["First", "Old", "Second"]);
}
