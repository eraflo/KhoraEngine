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

//! What a game save keeps of the simulation: where it put an entity and how
//! it moves it, when that says more than the level does.

use khora_core::asset::AssetUUID;
use khora_core::math::{AffineTransform, Mat4, Quat, Vec3};
use khora_core::physics::RigidBodyHandle;
use khora_data::ecs::{
    BodyMotion, GlobalTransform, Name, Parent, RigidBody, SimulatedTransform, Transform,
};
use khora_data::scene::{capture_save, compose, prepare_game, NoStamps};

use super::*;

/// Returns `playing`, a game started from `level`, as a load of its save gives it back.
fn save_and_load(playing: &World, level: &SceneRecord) -> World {
    let save = capture_save(playing, AssetUUID::new(), level, &NoStamps)
        .unwrap_or_else(|error| panic!("the game does not save: {error}"));
    let mut loaded = World::new();
    compose(level, &save, &NoStamps)
        .and_then(|record| prepare_game(&mut loaded, &record))
        .unwrap_or_else(|error| panic!("the game does not load: {error}"))
        .commit(&mut loaded, Identity::Keep);
    loaded
}

/// A turn about a slanted axis, so no component of it is trivially right.
fn turn(degrees: f32) -> Quat {
    Quat::from_axis_angle(Vec3::new(0.48, 0.6, 0.64), degrees.to_radians())
}

/// The handle of a body the provider was given, as every simulated one is.
const GIVEN: Option<RigidBodyHandle> = Some(RigidBodyHandle(1));

/// A body of a level, authored under `parent` or in the world.
struct Body {
    world: World,
    entity: EntityId,
    level: SceneRecord,
    /// Where the hierarchy draws the body as authored.
    placed: AffineTransform,
}

impl Body {
    /// Places a body by `local` under a parent drawn as `parent`, if any.
    fn placed(parent: Option<Transform>, local: Transform, body: RigidBody) -> Self {
        let mut world = World::new();
        let parent = parent.map(|parent| {
            let drawn = parent.to_mat4();
            (
                world.spawn((parent, GlobalTransform::new(drawn))),
                parent.to_mat4(),
            )
        });
        let placed = parent.map_or(Mat4::IDENTITY, |(_, drawn)| drawn) * local.to_mat4();
        let entity = world.spawn((local, GlobalTransform::new(placed), body));
        if let Some((parent, _)) = parent {
            assert!(world.set_parent(entity, Some(parent)));
        }
        let entities: Vec<EntityId> = world.iter_entities().collect();
        for entity in entities {
            world.mark_authored(entity).expect("authored");
        }
        let level = capture_world(&world).expect("the level is captured");
        Self {
            world,
            entity,
            level,
            placed: placed.into(),
        }
    }

    /// Has the simulation hold the body `moved` metres and `turned` away from
    /// its authored place, going at `motion`.
    fn simulated(mut self, moved: Vec3, turned: Quat, motion: BodyMotion) -> Self {
        let pose = SimulatedTransform::from_parts(
            self.placed.translation() + moved,
            turned * self.placed.rotation(),
        );
        self.world
            .add_component(self.entity, pose)
            .expect("the pose attaches");
        self.world
            .add_component(self.entity, motion)
            .expect("the motion attaches");
        self.world
            .get_mut::<RigidBody>(self.entity)
            .expect("the entity has a body")
            .handle = GIVEN;
        self
    }

    /// Returns the pose and the motion the body has once saved and loaded.
    fn kept(&self) -> (Option<SimulatedTransform>, Option<BodyMotion>) {
        let loaded = save_and_load(&self.world, &self.level);
        let id = self.world.persistent_id(self.entity).expect("alive");
        let back = loaded.entity_with_id(id).expect("the body is loaded");
        (
            loaded.get::<SimulatedTransform>(back).copied(),
            loaded.get::<BodyMotion>(back).copied(),
        )
    }
}

/// A body at rest: no speed, asleep.
const AT_REST: BodyMotion = BodyMotion {
    linear: Vec3::ZERO,
    angular: Vec3::ZERO,
    asleep: true,
};

/// The parents a pose is tried under, each with its name.
///
/// The scaled ones tell a distance in the world from one in the parent's units.
fn parents() -> [(&'static str, Option<Transform>); 5] {
    let at = Vec3::new(3.0, -1.0, 2.0);
    let sized = |scale: f32| Transform::new(at, turn(70.0), Vec3::new(scale, scale, scale));
    [
        ("no parent", None),
        ("a moved parent", Some(Transform::from_translation(at))),
        ("a moved and turned parent", Some(sized(1.0))),
        ("a parent a hundredth in size", Some(sized(0.01))),
        ("a parent a hundred times in size", Some(sized(100.0))),
    ]
}

/// A pose is saved once it is more than five millimetres or a tenth of a degree
/// from where the level puts the entity, measured in the world whatever the
/// parent.
#[test]
fn a_pose_is_kept_past_five_millimetres_or_a_tenth_of_a_degree() {
    let local = Transform::new(Vec3::new(0.02, 0.01, -0.03), turn(25.0), Vec3::ONE);
    let along = Vec3::new(0.6, 0.0, 0.8);
    let still = Quat::IDENTITY;
    for (under, parent) in parents() {
        for (what, moved, turned, kept) in [
            ("in place", Vec3::ZERO, still, false),
            ("moved 4 mm", along * 4e-3, still, false),
            ("moved 6 mm", along * 6e-3, still, true),
            ("turned 0.08 degree", Vec3::ZERO, turn(0.08), false),
            ("turned 0.12 degree", Vec3::ZERO, turn(0.12), true),
        ] {
            let body = Body::placed(parent, local, RigidBody::new_dynamic(1.0))
                .simulated(moved, turned, AT_REST);
            let (pose, motion) = body.kept();
            let given = body.world.get::<SimulatedTransform>(body.entity).copied();
            assert_eq!(
                pose,
                given.filter(|_| kept),
                "the pose of a body {what}, under {under}"
            );
            assert_eq!(
                motion,
                kept.then_some(AT_REST),
                "the motion of a body at rest {what}, under {under}: kept with its pose"
            );
        }
    }
}

/// Where the level puts an entity is under its parent as drawn: a body riding
/// a simulated parent is compared with where that parent went.
#[test]
fn a_pose_is_compared_under_the_parent_as_it_is_drawn() {
    let raised = Vec3::new(0.0, 5.0, 0.0);
    let on = |moved: Vec3| {
        let mut body = Body::placed(
            Some(Transform::identity()),
            Transform::from_translation(Vec3::X),
            RigidBody::new_dynamic(1.0),
        );
        let parent = body.world.get::<Parent>(body.entity).expect("a parent").0;
        // Drawn away from its own `Transform`, as a simulated parent is.
        *body
            .world
            .get_mut::<GlobalTransform>(parent)
            .expect("the parent is drawn") = GlobalTransform::at_position(raised);
        body.simulated(moved, Quat::IDENTITY, AT_REST).kept().0
    };

    assert_eq!(on(raised), None, "the body went where its parent did");
    assert_eq!(
        on(Vec3::ZERO),
        Some(SimulatedTransform::from_parts(Vec3::X, Quat::IDENTITY)),
        "the body stayed where its parent left it"
    );
}

/// A mirrored body lying where the level put it is lying there: the turn a
/// solver gives a mirrored entity is not a move.
#[test]
fn a_mirrored_body_in_place_is_not_kept() {
    for scale in [Vec3::new(1.0, 1.0, -2.0), Vec3::new(-1.0, 3.0, 1.0)] {
        let body = Body::placed(
            None,
            Transform::new(Vec3::Y, turn(40.0), scale),
            RigidBody::new_dynamic(1.0),
        );
        let in_place = body.simulated(Vec3::ZERO, Quat::IDENTITY, AT_REST);
        assert_eq!(in_place.kept(), (None, None), "scaled {scale:?}, in place");
    }
    let body = Body::placed(
        None,
        Transform::new(Vec3::Y, turn(40.0), Vec3::new(1.0, 1.0, -2.0)),
        RigidBody::new_dynamic(1.0),
    );
    let turned = body.simulated(Vec3::ZERO, turn(5.0), AT_REST);
    assert!(turned.kept().0.is_some(), "mirrored and turned 5 degrees");
}

/// A pose with nothing to compare it with is kept, and an entity whose parent
/// is gone is compared in the world.
#[test]
fn a_pose_without_a_place_of_its_own_is_kept() {
    let mut world = World::new();
    let door = world.spawn((Transform::identity(), Name::new("Door")));
    world.mark_authored(door).expect("authored");
    let level = capture_world(&world).expect("the level is captured");
    let at = Vec3::new(1.0, 2.0, 3.0);
    let pose = SimulatedTransform::from_parts(at, Quat::IDENTITY);
    let gone = world.spawn(Name::new("Gone"));
    assert!(world.despawn(gone));
    let unplaced = world.spawn((Name::new("Unplaced"), pose));
    let in_place = world.spawn((Transform::from_translation(at), pose, Parent(gone)));
    let moved = world.spawn((Transform::identity(), pose, Parent(gone)));

    let loaded = save_and_load(&world, &level);

    for (what, entity, kept) in [
        ("without a `Transform`", unplaced, true),
        ("in place, its parent gone", in_place, false),
        ("moved, its parent gone", moved, true),
    ] {
        let id = world.persistent_id(entity).expect("alive");
        let back = loaded.entity_with_id(id).expect("loaded");
        assert_eq!(
            loaded.get::<SimulatedTransform>(back).copied(),
            kept.then_some(pose),
            "the pose of an entity {what}"
        );
    }
}

/// A body in place is saved with its motion once it moves, or once its author
/// starts it with a velocity it would otherwise be given again.
#[test]
fn a_motion_is_kept_when_the_body_moves_or_was_started() {
    let along = Vec3::new(0.6, 0.0, 0.8);
    let linear = |speed: f32| BodyMotion {
        linear: along * speed,
        ..BodyMotion::default()
    };
    let angular = |speed: f32| BodyMotion {
        angular: along * speed,
        ..BodyMotion::default()
    };
    let still = RigidBody::new_dynamic(1.0);
    let thrown = RigidBody {
        initial_velocity: Vec3::new(0.0, 3.0, 0.0),
        ..RigidBody::new_dynamic(1.0)
    };
    let spun = RigidBody {
        initial_angular_velocity: Vec3::new(0.0, 0.0, 2.0),
        ..RigidBody::new_dynamic(1.0)
    };
    for (what, body, motion, kept) in [
        ("asleep", &still, AT_REST, false),
        ("at 0.008 m/s", &still, linear(0.008), false),
        ("at 0.012 m/s", &still, linear(0.012), true),
        ("at 0.008 rad/s", &still, angular(0.008), false),
        ("at 0.012 rad/s", &still, angular(0.012), true),
        ("at rest, thrown by its author", &thrown, AT_REST, true),
        ("at rest, spun by its author", &spun, AT_REST, true),
    ] {
        let body = Body::placed(None, Transform::from_translation(Vec3::Y), body.clone())
            .simulated(Vec3::ZERO, Quat::IDENTITY, motion);
        assert_eq!(
            body.kept(),
            (None, kept.then_some(motion)),
            "a body in place, {what}"
        );
    }
}

/// A motion is kept with the pose, however slow the body is.
#[test]
fn a_motion_is_kept_with_the_pose() {
    for motion in [
        AT_REST,
        BodyMotion::default(),
        BodyMotion {
            linear: Vec3::new(0.001, 0.0, 0.0),
            ..BodyMotion::default()
        },
    ] {
        let body = Body::placed(None, Transform::identity(), RigidBody::new_dynamic(1.0))
            .simulated(Vec3::X, Quat::IDENTITY, motion);
        assert_eq!(body.kept().1, Some(motion));
    }
}

/// The state a simulation is in is a game save's alone: a scene captured in
/// the middle of play holds none of it, however far the body went.
#[test]
fn a_scene_never_holds_the_simulated_state() {
    let moving = BodyMotion {
        linear: Vec3::new(4.0, 0.0, 0.0),
        ..BodyMotion::default()
    };
    let body = Body::placed(None, Transform::identity(), RigidBody::new_dynamic(1.0)).simulated(
        Vec3::X,
        turn(30.0),
        moving,
    );
    assert_eq!(body.kept().1, Some(moving), "premise: a game save holds it");

    let scene = capture_world(&body.world).expect("the scene is captured");

    for page in &scene.pages {
        for simulated in ["SimulatedTransform", "BodyMotion"] {
            assert!(
                page.components.iter().all(|name| name != simulated),
                "a scene holds `{simulated}`"
            );
        }
    }
}

/// Reading a save back drops nothing of what it holds: a pose that, away from
/// its hierarchy, looks like the authored one is still the one the game gave,
/// and a motion under the limits is still the one kept for another reason.
///
/// So for an entity of the level as for one the game made, saved whole.
#[test]
fn a_scratch_reading_keeps_every_resumed_component() {
    let local = Vec3::new(0.0, 1.0, 0.0);
    let slow = BodyMotion {
        linear: Vec3::new(0.0, 0.002, 0.0),
        ..BodyMotion::default()
    };
    // In the world, each body is where its `Transform` alone would put it: ten
    // metres away from where its parent does.
    let mut body = Body::placed(
        Some(Transform::from_translation(Vec3::new(10.0, 0.0, 0.0))),
        Transform::from_translation(local),
        RigidBody::new_dynamic(1.0),
    )
    .simulated(Vec3::new(-10.0, 0.0, 0.0), Quat::IDENTITY, slow);
    let parent = body.world.get::<Parent>(body.entity).expect("a parent").0;
    let pose = SimulatedTransform::from_parts(local, Quat::IDENTITY);
    let made = body.world.spawn((
        Transform::from_translation(local),
        GlobalTransform::at_position(Vec3::new(10.0, 1.0, 0.0)),
        RigidBody {
            handle: GIVEN,
            ..RigidBody::new_dynamic(1.0)
        },
        pose,
        slow,
    ));
    assert!(body.world.set_parent(made, Some(parent)));

    let loaded = save_and_load(&body.world, &body.level);

    for (what, entity) in [("of the level", body.entity), ("made in play", made)] {
        let id = body.world.persistent_id(entity).expect("alive");
        let back = loaded.entity_with_id(id).expect("the body is loaded");
        assert_eq!(
            loaded.get::<SimulatedTransform>(back),
            Some(&pose),
            "the pose of a body {what}"
        );
        assert_eq!(
            loaded.get::<BodyMotion>(back),
            Some(&slow),
            "the motion of a body {what}"
        );
    }
}
