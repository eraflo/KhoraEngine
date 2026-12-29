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

//! Hands an entity back to its author when the simulation lets go of it.
//!
//! The entity stays where it is drawn: its `Transform` takes that pose in its
//! parent's frame, and [`SimulatedTransform`] and `BodyMotion` go. This is the
//! only write physics makes to an `Authored` component. Dropping the pose
//! instead would send a released body back to where the level placed it.

use crate::ecs::SystemContext;
use khora_core::ecs::entity::EntityId;
use khora_core::lane::OutputDeck;
use khora_core::math::{AffineTransform, Mat4, Vec3};
use khora_core::Runtime;

use crate::ecs::{
    BodyMotion, Collider, DataSystemRegistration, GlobalTransform, KinematicCharacterController,
    Parent, RigidBody, Simulated, SimulatedTransform, Teleported, TickPhase, Transform, Without,
    World,
};

/// Releases every entity that carries a simulated pose and is not simulated.
pub fn physics_release_system(world: &mut World) {
    let released: Vec<EntityId> = world
        .query::<(EntityId, &SimulatedTransform)>()
        .map(|(entity, _)| entity)
        .filter(|&entity| !is_simulated(world, entity))
        .collect();

    for entity in released {
        // A move declared this frame already won: propagation drew the
        // authored pose, and the author's `Transform` is the one to keep.
        if world.get::<Teleported>(entity).is_none() {
            if let Some(placed) = handed_back(world, entity) {
                if let Some(mut transform) = world.get_mut::<Transform>(entity) {
                    *transform = placed;
                }
            }
        }
        let _ = world.remove_component::<SimulatedTransform>(entity);
    }
    forget_lost_bodies(world);
}

/// Takes what was known of its body off every entity that has none, a character's too:
/// a body given to it later starts as its author says.
fn forget_lost_bodies(world: &mut World) {
    let moved = world.query::<(EntityId, &BodyMotion, Without<RigidBody>)>();
    let moved: Vec<EntityId> = moved.map(|(entity, _, _)| entity).collect();
    let known = world.query::<(EntityId, &Simulated, Without<RigidBody>)>();
    let known: Vec<EntityId> = known.map(|(entity, _, _)| entity).collect();
    for entity in moved {
        let _ = world.remove_component::<BodyMotion>(entity);
    }
    for entity in known {
        let _ = world.remove_component::<Simulated>(entity);
    }
}

/// Returns whether something still drives the entity's pose.
fn is_simulated(world: &World, entity: EntityId) -> bool {
    world.get::<RigidBody>(entity).is_some()
        || (world.get::<KinematicCharacterController>(entity).is_some()
            && world.get::<Collider>(entity).is_some())
}

/// Returns the local `Transform` that composes, under the entity's parent as it is
/// this frame, to the pose the entity is drawn at.
///
/// Exact unless the parent is scaled unevenly and the entity is turned against
/// its axes: the hierarchy then draws a sheared child, which no `Transform`
/// avoids, while a simulated pose is drawn unsheared. The entity keeps its
/// place and its turn, and takes the shape any child of that parent has.
fn handed_back(world: &World, entity: EntityId) -> Option<Transform> {
    let drawn = Mat4::from(world.get::<GlobalTransform>(entity)?.0);
    let local = match world.get::<Parent>(entity) {
        Some(parent) => inverse_of(Mat4::from(world.get::<GlobalTransform>(parent.0)?.0))? * drawn,
        None => drawn,
    };
    let authored = world.get::<Transform>(entity)?;
    Transform::from_mat4(local, authored)
}

/// Returns the inverse of a parent's world matrix, whatever its size.
///
/// Dividing the scale out first leaves a matrix of unit axes to invert, and
/// the scale is undone exactly, so a parent at any scale (a model exported in
/// centimetres) releases its child where it is.
fn inverse_of(parent: Mat4) -> Option<Mat4> {
    let affine = AffineTransform::from(parent);
    let scale = affine.scale();
    if !(scale.min_element() > 0.0 && is_finite(scale)) {
        return None;
    }
    let unit = parent * Mat4::from_scale(Vec3::new(1.0 / scale.x, 1.0 / scale.y, 1.0 / scale.z));
    let inverse = unit.affine_inverse()?;
    Some(Mat4::from_scale(Vec3::new(1.0 / scale.x, 1.0 / scale.y, 1.0 / scale.z)) * inverse)
}

fn is_finite(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

fn physics_release_entry(
    world: &mut World,
    _runtime: &Runtime,
    _deck: &mut OutputDeck,
    _ctx: SystemContext,
) {
    physics_release_system(world);
}

inventory::submit! {
    DataSystemRegistration {
        name: "physics_release",
        phase: TickPhase::PostSimulation,
        run: physics_release_entry,
        order_hint: 0,
        // The release frame is drawn from the simulated pose, and the parent's
        // world pose read here is this frame's.
        runs_after: &["transform_propagation"],
        observes: &[],
        role: crate::ecs::Role::Upkeep,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use khora_core::math::{Quat, Vec3};

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn a_released_root_takes_the_pose_it_is_drawn_at() {
        let mut world = World::new();
        let turn = Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), 0.7);
        let drawn = Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0))
            * Mat4::from_quat(turn)
            * Mat4::from_scale(Vec3::new(2.0, 2.0, 2.0));
        let entity = world.spawn((
            Transform::new(Vec3::ZERO, Quat::IDENTITY, Vec3::new(2.0, 2.0, 2.0)),
            GlobalTransform::new(drawn),
            SimulatedTransform::from_parts(Vec3::new(1.0, 2.0, 3.0), turn),
        ));

        physics_release_system(&mut world);

        let placed = *world.get::<Transform>(entity).unwrap();
        assert!(close(placed.translation, Vec3::new(1.0, 2.0, 3.0)));
        assert!(close(placed.scale, Vec3::new(2.0, 2.0, 2.0)));
        assert!(placed.rotation.dot(turn).abs() > 1.0 - 1e-5);
        assert!(world.get::<SimulatedTransform>(entity).is_none());
    }

    #[test]
    fn a_body_still_simulated_is_left_alone() {
        let mut world = World::new();
        let entity = world.spawn((
            Transform::identity(),
            GlobalTransform::identity(),
            RigidBody::new_dynamic(1.0),
            SimulatedTransform::from_parts(Vec3::new(0.0, 5.0, 0.0), Quat::IDENTITY),
        ));

        physics_release_system(&mut world);

        assert!(world.get::<SimulatedTransform>(entity).is_some());
        assert_eq!(
            world.get::<Transform>(entity).unwrap().translation,
            Vec3::ZERO
        );
    }

    #[test]
    fn a_release_moved_the_same_frame_keeps_the_authored_move() {
        let mut world = World::new();
        let entity = world.spawn((
            Transform::from_translation(Vec3::new(9.0, 0.0, 0.0)),
            GlobalTransform::new(Mat4::from_translation(Vec3::new(9.0, 0.0, 0.0))),
            SimulatedTransform::from_parts(Vec3::new(0.0, 5.0, 0.0), Quat::IDENTITY),
            Teleported,
        ));

        physics_release_system(&mut world);

        assert!(close(
            world.get::<Transform>(entity).unwrap().translation,
            Vec3::new(9.0, 0.0, 0.0)
        ));
        assert!(world.get::<SimulatedTransform>(entity).is_none());
    }
}
