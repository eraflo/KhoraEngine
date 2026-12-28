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

//! What the simulation was doing when a sheet was laid goes on when it is
//! wiped: every body is made again in the provider that ran on meanwhile, and
//! nothing of the time undone stays there.

use khora_core::ecs::entity::EntityId;
use khora_core::math::{Quat, Vec3};
use khora_core::physics::CollisionKind;
use khora_data::ecs::{
    ActiveEvents, BodyMotion, Collider, GlobalTransform, KinematicCharacterController, RigidBody,
    Transform,
};

use super::rig::{angle_between_degrees, Rig, HALF};

/// Where a body is drawn, how it is turned, how it moves and how it spins.
type Course = (Vec3, Quat, Vec3, Vec3);

/// A crate's collider.
fn crate_collider() -> Collider {
    Collider::new_box(Vec3::new(HALF, HALF, HALF))
}

/// A body of 8 kg its author throws at `velocity`.
fn thrown(velocity: Vec3) -> RigidBody {
    let mut body = RigidBody::new_dynamic(8.0);
    body.initial_velocity = velocity;
    body
}

/// Returns where `entity` is on its course.
fn course(rig: &Rig, entity: EntityId) -> Course {
    let drawn = rig.world.get::<GlobalTransform>(entity).expect("drawn").0;
    let motion = rig.world.get::<BodyMotion>(entity).copied();
    let motion = motion.unwrap_or_default();
    (
        drawn.translation(),
        drawn.rotation(),
        motion.linear,
        motion.angular,
    )
}

/// Runs `frames` frames, and returns the course `entity` followed.
fn follow(rig: &mut Rig, entity: EntityId, frames: usize) -> Vec<Course> {
    (0..frames)
        .map(|_| {
            rig.frame();
            course(rig, entity)
        })
        .collect()
}

/// Asserts `after` is the course `before` was.
#[track_caller]
fn assert_same_course(before: &[Course], after: &[Course]) {
    for (frame, (was, is)) in before.iter().zip(after).enumerate() {
        let turned = angle_between_degrees(was.1, is.1);
        assert!(
            (is.0 - was.0).length() < 1e-2 && turned < 0.5,
            "frame {frame} after the return: at {:?}, {turned} degrees off; it was at {:?}",
            is.0,
            was.0
        );
        assert!(
            (is.2 - was.2).length() < 1e-2 && (is.3 - was.3).length() < 1e-2,
            "frame {frame} after the return: it moves at {:?} and turns at {:?}; it moved at \
             {:?} and turned at {:?}",
            is.2,
            is.3,
            was.2,
            was.3
        );
    }
}

/// Whether the provider holds `entity`'s body at rest.
fn is_asleep(rig: &Rig, entity: EntityId) -> bool {
    let body = rig.world.get::<RigidBody>(entity).expect("a body");
    let handle = body.handle.expect("known by the provider");
    let provider = rig.provider.lock().expect("provider mutex");
    provider.is_body_asleep(handle)
}

/// How many bodies and colliders the provider holds.
fn held_by_the_provider(rig: &Rig) -> (usize, usize) {
    let provider = rig.provider.lock().expect("provider mutex");
    let bodies = provider.get_all_bodies().len();
    (bodies, provider.get_all_colliders().len())
}

/// **Bodies are made again where the photo left them**: one in the air follows the very
/// path it took from there, at its speed and its spin, one at rest is asleep, and one
/// destroyed since is back, whatever was done to them, twice over.
#[test]
fn bodies_are_made_again_where_the_photo_left_them() {
    let mut rig = Rig::new();
    rig.spawn_ground();
    let resting = rig.spawn_crate(Vec3::new(20.0, HALF, 0.0));
    let destroyed = rig.spawn_crate(Vec3::new(30.0, HALF, 0.0));
    rig.frames(300);
    // It tips over the edge of a ledge: its speed and its spin are the fall's.
    rig.spawn_body(
        Transform::from_translation(Vec3::new(-0.6, 19.0, 0.0)),
        RigidBody::new_static(),
        Collider::new_box(Vec3::new(0.5, 0.5, 0.5)),
    );
    let flying = rig.spawn_body(
        Transform::from_translation(Vec3::new(0.0, 20.0, 0.0)),
        thrown(Vec3::new(0.5, 0.0, 0.0)),
        crate_collider(),
    );
    rig.frames(100);
    let laid = course(&rig, flying);
    assert!(
        laid.2.y < -5.0 && laid.3.length() > 0.5,
        "premise: it falls, spinning: {laid:?}"
    );
    assert!(is_asleep(&rig, resting), "premise: the crate is asleep");
    let (rests, held) = (course(&rig, resting), held_by_the_provider(&rig));

    rig.world.lay_sheet();
    let before = follow(&mut rig, flying, 30);

    for _ in 0..2 {
        *rig.world.get_mut::<RigidBody>(flying).expect("a body") = thrown(Vec3::X);
        rig.teleport(
            resting,
            Transform::from_translation(Vec3::new(25.0, 6.0, 0.0)),
        );
        rig.world.despawn(destroyed);
        rig.frames(40);
        assert!(!is_asleep(&rig, resting), "premise: it was woken");

        assert!(rig.world.wipe_sheet().is_some());
        let after = follow(&mut rig, flying, 30);

        assert_same_course(&before, &after);
        for crate_id in [resting, destroyed] {
            assert!(is_asleep(&rig, crate_id), "a crate at rest was woken");
        }
        let strayed = (course(&rig, resting).0 - rests.0).length();
        assert!(strayed < 1e-3, "the crate at rest strayed by {strayed} m");
        assert_eq!(held_by_the_provider(&rig), held, "bodies and colliders");
    }
}

/// **Nothing made since stays in the provider**: a crate, a wall with no body and a
/// character are gone from it by the next frame, and what was there is there once.
#[test]
fn nothing_made_since_stays_in_the_provider() {
    let mut rig = Rig::new();
    rig.spawn_ground();
    let crate_id = rig.spawn_crate(Vec3::new(0.0, HALF, 0.0));
    let character = rig.spawn_character(Vec3::new(5.0, HALF, 0.0));
    rig.frames(10);
    let held = held_by_the_provider(&rig);
    assert_eq!(
        held,
        (2, 3),
        "premise: the ground, the crate, the character"
    );
    rig.world.lay_sheet();

    rig.walk_for(character, Vec3::new(0.05, 0.0, 0.0), 30);
    rig.spawn_crate(Vec3::new(0.0, 3.0, 0.0));
    let wall = Transform::from_translation(Vec3::new(-4.0, 1.0, 0.0));
    rig.spawn_standalone(wall, crate_collider());
    rig.spawn_character(Vec3::new(9.0, HALF, 0.0));
    rig.world
        .remove_component::<RigidBody>(crate_id)
        .expect("the crate had a body");
    rig.frames(10);
    assert_ne!(held_by_the_provider(&rig), held, "premise: it differs");

    assert!(rig.world.wipe_sheet().is_some());
    rig.frame();

    assert_eq!(held_by_the_provider(&rig), held);
    assert!(rig.top_under(-4.0, 0.0).is_some_and(|top| top < 0.1));
    assert!(rig.top_under(0.0, 0.0).is_some_and(|top| top < 1.0));
    let stands = rig.top_under(5.0, 0.0).expect("something is there");
    assert!(
        (stands - 2.0 * HALF).abs() < 0.05,
        "the character is not back: {stands}"
    );
    assert!(rig
        .world
        .get::<KinematicCharacterController>(character)
        .is_some());
}

/// **A return tells no separation**: what touched the ground when the photo was taken is
/// made again there, and the crate that is gone names nobody.
#[test]
fn a_return_tells_no_separation() {
    let mut rig = Rig::new();
    let ground = rig.spawn_ground();
    let crate_id = rig.spawn_crate(Vec3::new(0.0, HALF + 0.2, 0.0));
    for entity in [ground, crate_id] {
        let marked = rig.world.add_component(entity, ActiveEvents);
        marked.expect("its contacts are reported");
    }
    rig.frames(60);
    let touches = rig.contacts_between(ground, crate_id);
    assert_eq!(
        touches.last(),
        Some(&CollisionKind::Started),
        "premise: the crate lies on the ground: {touches:?}"
    );
    rig.world.lay_sheet();
    let since = rig.spawn_crate(Vec3::new(6.0, HALF + 0.1, 0.0));
    rig.world
        .add_component(since, ActiveEvents)
        .expect("its contacts are reported");
    rig.frames(60);
    let told = rig.contacts_between(ground, since);
    assert_eq!(told, [CollisionKind::Started], "premise: it landed");

    assert!(rig.world.wipe_sheet().is_some());
    rig.frames(60);

    let since_the_return = rig
        .contacts_between(ground, crate_id)
        .split_off(touches.len());
    assert!(
        !since_the_return.contains(&CollisionKind::Stopped),
        "the crate never left the ground: {since_the_return:?}"
    );
    let told = rig.contacts_between(ground, since);
    assert_eq!(told, [CollisionKind::Started], "it names an entity gone");
}

/// A body no frame had started yet when the photo was taken starts as its author says,
/// and so does one that had just taken another's place: neither takes a motion that was
/// never its own.
#[test]
fn a_body_not_started_at_the_photo_starts_as_its_author_says() {
    let up = Vec3::new(0.0, 0.0, 6.0);
    let mut rig = Rig::new();
    let replaced = rig.spawn_body(
        Transform::from_translation(Vec3::new(0.0, 200.0, 0.0)),
        thrown(Vec3::new(1.0, 0.0, 0.0)),
        crate_collider(),
    );
    rig.frames(60);
    *rig.world.get_mut::<RigidBody>(replaced).expect("a body") = thrown(up);
    let new = rig.spawn_body(
        Transform::from_translation(Vec3::new(50.0, 200.0, 0.0)),
        thrown(up),
        crate_collider(),
    );
    rig.world.lay_sheet();
    let before = [replaced, new].map(|entity| (entity, course(&rig, entity).0));
    rig.frames(30);

    assert!(rig.world.wipe_sheet().is_some());
    for (entity, at) in before {
        assert_eq!(course(&rig, entity).0, at, "where it stood");
    }
    rig.frame();

    for (entity, _) in before {
        let velocity = rig.velocity(entity);
        assert!(
            (velocity - up).length() < 0.35,
            "it starts at {velocity:?}, its author said {up:?}"
        );
    }
}
