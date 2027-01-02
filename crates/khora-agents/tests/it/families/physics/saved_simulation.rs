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

//! What the simulation was doing when a game was saved goes on when it is
//! loaded, in another session with a provider of its own.

use khora_core::asset::AssetUUID;
use khora_core::ecs::entity::EntityId;
use khora_core::math::{Quat, Vec3};
use khora_data::ecs::{
    BodyMotion, Collider, GlobalTransform, Parent, RigidBody, SimulatedTransform, Transform, World,
};
use khora_data::scene::{
    apply, capture_save, capture_world, compose, prepare_game, Identity, NoStamps, SceneRecord,
};

use super::rig::{angle_between_degrees, Rig, HALF, SIZE};

/// How far a body at rest may stray over a run and count as still, in metres.
const STILL: f32 = 1e-3;

/// Returns the game `playing`, started from `level`, saved and loaded over
/// `now`, the level as it is at the load.
fn save_and_load_over(playing: &Rig, level: &SceneRecord, now: &SceneRecord) -> Rig {
    let save = capture_save(&playing.world, AssetUUID::new(), level, &NoStamps)
        .unwrap_or_else(|error| panic!("the game does not save: {error}"));
    let game = compose(now, &save, &NoStamps)
        .unwrap_or_else(|error| panic!("the save is not laid over the level: {error}"));
    let mut world = World::new();
    prepare_game(&mut world, &game)
        .unwrap_or_else(|error| panic!("the game does not load: {error}"))
        .commit(&mut world, Identity::Keep);
    Rig::of(world)
}

/// Returns the game `playing`, started from `level`, saved and loaded over the same level.
fn save_and_load(playing: &Rig, level: &SceneRecord) -> Rig {
    save_and_load_over(playing, level, level)
}

/// Returns the level `rig` starts from: all it holds, authored.
fn level_of(rig: &mut Rig) -> SceneRecord {
    let entities: Vec<EntityId> = rig.world.iter_entities().collect();
    for entity in entities {
        rig.world.mark_authored(entity).expect("a live entity");
    }
    capture_world(&rig.world).expect("the level is captured")
}

/// Returns the entity of `loaded` that is `entity` of `saved`.
fn twin(saved: &Rig, loaded: &Rig, entity: EntityId) -> EntityId {
    let id = saved.world.persistent_id(entity).expect("a live entity");
    loaded
        .world
        .entity_with_id(id)
        .expect("the loaded game holds every saved entity")
}

/// A crate at `at` thrown at `velocity` as the game starts.
fn spawn_thrown(rig: &mut Rig, at: Vec3, velocity: Vec3) -> EntityId {
    let mut body = RigidBody::new_dynamic(8.0);
    body.initial_velocity = velocity;
    rig.spawn_body(Transform::from_translation(at), body, crate_collider())
}

/// A crate's collider, a box of [`SIZE`].
fn crate_collider() -> Collider {
    Collider::new_box(Vec3::new(HALF, HALF, HALF))
}

/// Where `entity` is drawn, and how it is turned.
fn drawn(rig: &Rig, entity: EntityId) -> (Vec3, Quat) {
    let pose = rig
        .world
        .get::<GlobalTransform>(entity)
        .expect("the entity is drawn")
        .0;
    (pose.translation(), pose.rotation())
}

/// How fast `entity` moves and turns.
fn motion(rig: &Rig, entity: EntityId) -> (Vec3, Vec3) {
    let motion = rig
        .world
        .get::<BodyMotion>(entity)
        .expect("a simulated body has a motion");
    (motion.linear, motion.angular)
}

/// Whether the provider holds `entity`'s body at rest.
fn is_asleep(rig: &Rig, entity: EntityId) -> bool {
    let handle = rig
        .world
        .get::<RigidBody>(entity)
        .and_then(|body| body.handle)
        .expect("a simulated body is known by the provider");
    rig.provider
        .lock()
        .expect("provider mutex")
        .is_body_asleep(handle)
}

/// Asserts `entity` came to rest: neither moving nor turning.
fn assert_at_rest(rig: &Rig, entity: EntityId) {
    let (linear, angular) = motion(rig, entity);
    assert!(
        linear.length() < 1e-2 && angular.length() < 1e-2,
        "premise: the body is at rest before the save; it moves at {linear:?}, turns at {angular:?}"
    );
}

/// Runs `frames` frames, asserting at each that every one of `bodies` is drawn
/// where it is paired with.
fn assert_stays(rig: &mut Rig, bodies: &[(EntityId, (Vec3, Quat))], frames: usize) {
    for frame in 1..=frames {
        rig.frame();
        for (index, (entity, (at, turned))) in bodies.iter().enumerate() {
            let (now, turn) = drawn(rig, *entity);
            let strayed = (now - *at).length();
            assert!(
                strayed < STILL,
                "body {index}, saved at {at:?}, is {strayed} m away at frame {frame} after the \
                 load: {now:?}"
            );
            let angle = angle_between_degrees(turn, *turned);
            assert!(
                angle < 0.1,
                "body {index} turned {angle} degrees by frame {frame} after the load"
            );
        }
    }
}

/// A crate knocked away by another is loaded where it came to rest: drawn
/// there from the first frame, and still there later.
#[test]
fn a_pushed_crate_is_saved_where_it_lies() {
    let mut playing = Rig::new();
    playing.spawn_ground();
    let pushed = playing.spawn_crate(Vec3::new(0.0, HALF, 0.0));
    let hammer = spawn_thrown(
        &mut playing,
        Vec3::new(-2.0, HALF, 0.1),
        Vec3::new(9.0, 0.0, 0.0),
    );
    let level = level_of(&mut playing);
    playing.frames(400);
    let lies = drawn(&playing, pushed);
    assert!(
        lies.0.x > 0.2,
        "premise: the crate was knocked away; it is at {:?}",
        lies.0
    );
    assert_at_rest(&playing, pushed);

    let mut loaded = save_and_load(&playing, &level);

    let bodies = [
        (twin(&playing, &loaded, pushed), lies),
        (twin(&playing, &loaded, hammer), drawn(&playing, hammer)),
    ];
    assert_stays(&mut loaded, &bodies, 200);
}

/// A body saved in flight follows the very path it was on: its speed and its
/// spin are the ones it had, not those its author started it with.
#[test]
fn a_moving_body_goes_on() {
    let mut playing = Rig::new();
    // It tips over the edge of a ledge: its speed and its spin are the fall's.
    playing.spawn_body(
        Transform::from_translation(Vec3::new(-0.6, 19.0, 0.0)),
        RigidBody::new_static(),
        Collider::new_box(Vec3::new(0.5, 0.5, 0.5)),
    );
    let flying = spawn_thrown(
        &mut playing,
        Vec3::new(0.0, 20.0, 0.0),
        Vec3::new(0.5, 0.0, 0.0),
    );
    let level = level_of(&mut playing);
    playing.frames(100);
    let (falling, spinning) = motion(&playing, flying);
    assert!(
        falling.y < -5.0 && spinning.length() > 0.5,
        "premise: the body falls at the save, spinning; it moves at {falling:?} and turns at \
         {spinning:?}"
    );

    let mut loaded = save_and_load(&playing, &level);

    let twin = twin(&playing, &loaded, flying);
    for frame in 1..=30 {
        playing.frame();
        loaded.frame();
        let ((at, turned), (now, turn)) = (drawn(&playing, flying), drawn(&loaded, twin));
        assert!(
            (now - at).length() < 1e-2 && angle_between_degrees(turn, turned) < 0.5,
            "frame {frame} after the load: the body is at {now:?}, {} degrees off its turn; the \
             game it was saved from has it at {at:?}",
            angle_between_degrees(turn, turned)
        );
        let ((speed, spin), (speed_now, spin_now)) =
            (motion(&playing, flying), motion(&loaded, twin));
        assert!(
            (speed_now - speed).length() < 1e-2 && (spin_now - spin).length() < 1e-2,
            "frame {frame} after the load: the body moves at {speed_now:?} and turns at \
             {spin_now:?}; it would have moved at {speed:?} and turned at {spin:?}"
        );
    }
}

/// Of a crate that never left its place, a save says nothing: moved since by
/// its author, it is loaded where the level now puts it.
///
/// The level puts it exactly on the ground, into which the solver lets it sink
/// by a millimetre or so: that is no move. Beside it, one that was dropped stays where it fell.
#[test]
fn a_crate_at_rest_where_the_level_put_it_follows_a_patch() {
    let mut playing = Rig::new();
    playing.spawn_ground();
    let resting = playing.spawn_crate(Vec3::new(1.0, HALF, 0.0));
    let dropped = playing.spawn_crate(Vec3::new(-5.0, 2.0, 0.0));
    let level = level_of(&mut playing);
    playing.frames(200);
    assert_at_rest(&playing, resting);
    let fell = drawn(&playing, dropped);

    // The author moves both crates.
    let mut patched = World::new();
    apply(&mut patched, &level, Identity::Keep).expect("the level loads");
    let moved_to = Vec3::new(4.0, HALF, 2.0);
    for (entity, to) in [(resting, moved_to), (dropped, Vec3::new(-9.0, 2.0, 5.0))] {
        let id = playing.world.persistent_id(entity).expect("a live entity");
        let entity = patched.entity_with_id(id).expect("the level holds it");
        patched
            .get_mut::<Transform>(entity)
            .expect("a crate is placed")
            .translation = to;
    }
    let patched = capture_world(&patched).expect("the patched level is captured");

    let mut loaded = save_and_load_over(&playing, &level, &patched);

    let resting = twin(&playing, &loaded, resting);
    assert!(
        loaded.world.get::<SimulatedTransform>(resting).is_none()
            && loaded.world.get::<BodyMotion>(resting).is_none(),
        "the save holds the simulated state of a crate that is where the level put it"
    );
    let dropped = twin(&playing, &loaded, dropped);
    loaded.frames(60);
    let (at, _) = drawn(&loaded, resting);
    assert!(
        (at - moved_to).length() < 5e-3,
        "the author moved the crate to {moved_to:?}; it is loaded at {at:?}"
    );
    let (at, _) = drawn(&loaded, dropped);
    assert!(
        (at - fell.0).length() < 5e-3,
        "the crate fell to {:?} in the saved game; it is loaded at {at:?}",
        fell.0
    );
}

/// A body is where the simulation put it in the world, wherever its parent
/// went: one that never moved while its parent did, and one that fell.
#[test]
fn a_body_under_a_moved_parent_keeps_its_world_pose() {
    let mut playing = Rig::new();
    playing.spawn_ground();
    let placed = Transform::new(
        Vec3::new(10.0, 0.0, 0.0),
        Quat::from_axis_angle(Vec3::Y, 90f32.to_radians()),
        Vec3::new(1.0, 1.0, 1.0),
    );
    let parent = playing
        .world
        .spawn((placed, GlobalTransform::new(placed.to_mat4())));
    let mut child = |local: Vec3| {
        let local = Transform::from_translation(local);
        playing.world.spawn((
            local,
            GlobalTransform::new(placed.to_mat4() * local.to_mat4()),
            Parent(parent),
            RigidBody::new_dynamic(8.0),
            crate_collider(),
        ))
    };
    let resting = child(Vec3::new(0.0, HALF, 0.0));
    let dropped = child(Vec3::new(0.0, 2.0, 3.0));
    let level = level_of(&mut playing);
    playing.frames(200);
    *playing
        .world
        .get_mut::<Transform>(parent)
        .expect("the parent is placed") = Transform::new(
        Vec3::new(-5.0, 0.0, 3.0),
        Quat::from_axis_angle(Vec3::Y, 30f32.to_radians()),
        Vec3::new(1.0, 1.0, 1.0),
    );
    playing.frames(5);
    let lies = [drawn(&playing, resting), drawn(&playing, dropped)];
    assert!(
        (lies[0].0 - Vec3::new(10.0, HALF, 0.0)).length() < 5e-3,
        "premise: a simulated body does not follow its parent; it is at {:?}",
        lies[0].0
    );

    let mut loaded = save_and_load(&playing, &level);

    let bodies = [
        (twin(&playing, &loaded, resting), lies[0]),
        (twin(&playing, &loaded, dropped), lies[1]),
    ];
    assert_stays(&mut loaded, &bodies, 120);
}

/// A pile at rest is loaded at rest: nothing of it moves until something
/// touches it, and then it does.
#[test]
fn a_pile_at_rest_stays_still_after_a_load() {
    let mut playing = Rig::new();
    playing.spawn_ground();
    let gap = 0.04;
    let mut pile = Vec::new();
    for level in 0..3 {
        for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            pile.push(playing.spawn_crate(Vec3::new(
                i as f32 * SIZE,
                HALF + gap + level as f32 * (SIZE + gap),
                j as f32 * SIZE,
            )));
        }
    }
    let level = level_of(&mut playing);
    playing.frames(400);
    for &crate_id in &pile {
        assert_at_rest(&playing, crate_id);
    }

    let mut loaded = save_and_load(&playing, &level);

    let bodies: Vec<(EntityId, (Vec3, Quat))> = pile
        .iter()
        .map(|&crate_id| (twin(&playing, &loaded, crate_id), drawn(&playing, crate_id)))
        .collect();
    for frames in [1, 199] {
        assert_stays(&mut loaded, &bodies, frames);
        for (index, (entity, _)) in bodies.iter().enumerate() {
            assert!(
                is_asleep(&loaded, *entity),
                "crate {index} of a pile saved at rest is simulated once the game is loaded"
            );
        }
    }

    spawn_thrown(
        &mut loaded,
        Vec3::new(-2.0, SIZE * 2.0, HALF),
        Vec3::new(12.0, 0.0, 0.0),
    );
    let mut woken = false;
    for _ in 0..120 {
        loaded.frame();
        woken |= bodies
            .iter()
            .any(|(entity, _)| !is_asleep(&loaded, *entity));
    }
    assert!(woken, "a crate thrown at the pile wakes none of it");
    let furthest = bodies
        .iter()
        .map(|(entity, (at, _))| (drawn(&loaded, *entity).0 - *at).length())
        .fold(0.0, f32::max);
    assert!(
        furthest > 0.05,
        "a crate thrown at the pile moved it by {furthest} m"
    );
    for (index, (entity, _)) in bodies.iter().enumerate() {
        let (at, _) = drawn(&loaded, *entity);
        assert!(
            at.y > HALF - 0.05,
            "crate {index} of the woken pile sank into the ground: it is at {at:?}"
        );
    }
}

/// The velocity an author starts a crate with is spent once: at rest when the
/// game was saved, the crate is at rest when it is loaded.
#[test]
fn a_thrown_crate_that_came_to_rest_does_not_start_again() {
    let mut playing = Rig::new();
    playing.spawn_ground();
    let thrown = spawn_thrown(
        &mut playing,
        Vec3::new(0.0, HALF, 0.0),
        Vec3::new(5.0, 0.0, 0.0),
    );
    let level = level_of(&mut playing);
    playing.frames(400);
    let lies = drawn(&playing, thrown);
    assert!(
        lies.0.x > 0.5,
        "premise: the crate slid away; it is at {:?}",
        lies.0
    );
    assert_at_rest(&playing, thrown);

    let mut loaded = save_and_load(&playing, &level);

    let bodies = [(twin(&playing, &loaded, thrown), lies)];
    assert_stays(&mut loaded, &bodies, 200);
}

/// A crate thrown straight up that fell back on its own place is where the
/// level put it, and still is not thrown a second time.
#[test]
fn a_crate_thrown_up_that_fell_back_in_place_is_not_thrown_again() {
    let mut playing = Rig::new();
    playing.spawn_ground();
    let start = Vec3::new(0.0, HALF, 0.0);
    let thrown = spawn_thrown(&mut playing, start, Vec3::new(0.0, 3.0, 0.0));
    let level = level_of(&mut playing);
    playing.frames(400);
    let lies = drawn(&playing, thrown);
    assert!(
        (lies.0 - start).length() < 5e-3,
        "premise: the crate fell back in place; it is at {:?}",
        lies.0
    );
    assert_at_rest(&playing, thrown);

    let mut loaded = save_and_load(&playing, &level);

    // Loaded from the level's pose or from its own, a hair apart.
    let loaded_crate = twin(&playing, &loaded, thrown);
    for frame in 1..=120 {
        loaded.frame();
        let (at, _) = drawn(&loaded, loaded_crate);
        assert!(
            (at - lies.0).length() < 1e-2,
            "the crate, at rest at {:?} when the game was saved, is at {at:?} at frame {frame} \
             after the load",
            lies.0
        );
    }
}

/// A character is loaded where it walked to, stays there while it is asked
/// nothing, and walks on from there.
#[test]
fn a_character_is_saved_where_it_walked() {
    let mut playing = Rig::new();
    playing.spawn_ground();
    let character = playing.spawn_character(Vec3::new(0.0, HALF + 0.05, 0.0));
    let level = level_of(&mut playing);
    let step = Vec3::new(0.05, 0.0, 0.0);
    playing.walk_for(character, step, 60);
    playing.frame();
    let stands = drawn(&playing, character);
    assert!(
        stands.0.x > 2.0,
        "premise: the character walked away; it is at {:?}",
        stands.0
    );

    let mut loaded = save_and_load(&playing, &level);

    let character = twin(&playing, &loaded, character);
    assert_stays(&mut loaded, &[(character, stands)], 30);
    loaded.walk_for(character, step, 20);
    loaded.frame();
    let (at, _) = drawn(&loaded, character);
    assert!(
        (at.x - (stands.0.x + 20.0 * step.x)).abs() < 0.05,
        "the character walked 1 m on from {:?}; it is at {at:?}",
        stands.0
    );
}
