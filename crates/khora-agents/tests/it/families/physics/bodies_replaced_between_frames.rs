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

//! A body replaced before the frame that hands it to the provider: the motion
//! left on its entity is the former body's, and a save must not give it to the new one.

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::math::Vec3;
use khora_data::ecs::{Collider, RigidBody, Transform, World};
use khora_data::scene::{capture_save, compose, prepare_game, Identity, NoStamps, SceneRecord};

use super::rig::{Rig, HALF};

/// How the first body is thrown, and how the one put in its place is.
const FIRST: Vec3 = Vec3::new(1.0, 0.0, 0.0);
const SECOND: Vec3 = Vec3::new(0.0, 0.0, 6.0);

fn thrown(velocity: Vec3) -> RigidBody {
    let mut body = RigidBody::new_dynamic(8.0);
    body.initial_velocity = velocity;
    body
}

/// A crate that has been falling for a second, thrown at [`FIRST`].
fn falling() -> (Rig, EntityId) {
    let mut rig = Rig::new();
    let at = Transform::from_translation(Vec3::new(0.0, 200.0, 0.0));
    let collider = Collider::new_box(Vec3::new(HALF, HALF, HALF));
    let entity = rig.spawn_body(at, thrown(FIRST), collider);
    rig.frames(60);
    let velocity = rig.velocity(entity);
    assert!(velocity.y < -5.0, "premise: it falls, at {velocity:?}");
    (rig, entity)
}

/// `playing` saved and loaded in a session of its own, and `entity` in it.
fn save_and_load(playing: &Rig, entity: EntityId) -> (Rig, EntityId) {
    let level = SceneRecord::default();
    let save = capture_save(&playing.world, AssetUUID::new(), &level, &NoStamps)
        .unwrap_or_else(|error| panic!("the game does not save: {error}"));
    let mut world = World::new();
    compose(&level, &save, &NoStamps)
        .and_then(|record| prepare_game(&mut world, &record))
        .unwrap_or_else(|error| panic!("the game does not load: {error}"))
        .commit(&mut world, Identity::Keep);
    let id = playing.world.persistent_id(entity).expect("a live entity");
    let twin = world.entity_with_id(id).expect("the game holds it");
    (Rig::of(world), twin)
}

/// Puts a body thrown at [`SECOND`] in the place of `entity`'s.
fn replace(rig: &mut Rig, entity: EntityId) {
    *rig.world.get_mut::<RigidBody>(entity).expect("a body") = thrown(SECOND);
}

/// Asserts `entity` moves as a body just started at [`SECOND`] does, gravity aside.
#[track_caller]
fn assert_starts_anew(rig: &Rig, entity: EntityId) {
    let velocity = rig.velocity(entity);
    assert!(
        (velocity - SECOND).length() < 0.35,
        "the new body starts at {velocity:?}, its author said {SECOND:?}"
    );
}

/// A game saved right after it replaced a body loads the new one as it would
/// have gone on: thrown by its author.
#[test]
fn a_body_replaced_just_before_a_save_loads_with_its_own_velocity() {
    let (mut playing, entity) = falling();
    replace(&mut playing, entity);
    let (mut loaded, twin) = save_and_load(&playing, entity);
    playing.frame();
    assert_starts_anew(&playing, entity);

    loaded.frame();
    assert_starts_anew(&loaded, twin);
}

/// A loaded game that replaces a body before its first frame throws the new one
/// as its author says.
#[test]
fn a_loaded_body_replaced_before_the_first_frame_starts_anew() {
    let (playing, entity) = falling();
    let (mut loaded, twin) = save_and_load(&playing, entity);
    replace(&mut loaded, twin);
    loaded.frame();
    assert_starts_anew(&loaded, twin);
}
