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

//! [`SimulatedTransform`]: where the simulation put an entity, as opposed to
//! where its author did.
//!
//! See the book: concepts/physics.md, "Who owns a pose".

use khora_core::ecs::entity::EntityId;
use khora_core::math::{AffineTransform, Mat4, Quat, Vec3};
use khora_macros::Component;

use super::{GlobalTransform, Parent, Transform};
use crate::ecs::World;

/// How far from its authored place a pose is a move, in metres.
///
/// Above what a solver lets a resting body sink into what holds it (one to two
/// millimetres): a crate the level puts on a floor has not moved.
const MOVED: f32 = 0.005;

/// How far from its authored rotation a pose is a turn, in radians: a tenth of a degree.
const TURNED: f32 = 0.1 * std::f32::consts::PI / 180.0;

/// The world pose the simulation currently gives an entity, never composed with a parent.
///
/// Runtime state, absent from a scene; a game save keeps it where it is a move
/// from the authored pose. Present only while something simulates the entity.
/// [`transform_propagation`] prefers it over the authored `Transform` when it is there; [`physics_release`]
/// removes it once the entity has neither a body nor a character controller,
/// handing the pose back to the `Transform`.
///
/// [`transform_propagation`]: crate::ecs::systems::transform_propagation
/// [`physics_release`]: crate::ecs::systems::physics_release
#[derive(Debug, Clone, Copy, PartialEq, Component)]
#[component(domain = Spatial, provenance = Runtime, resumable = SimulatedTransform::is_moved)]
pub struct SimulatedTransform(pub AffineTransform);

impl SimulatedTransform {
    /// Creates the pose a provider just reported.
    ///
    /// It holds no scale: a solver never resizes a body, and a scale here would
    /// overwrite the author's on the way to `GlobalTransform`.
    pub fn from_parts(translation: Vec3, rotation: Quat) -> Self {
        Self(AffineTransform(
            Mat4::from_translation(translation) * Mat4::from_quat(rotation),
        ))
    }

    /// Returns the world position.
    pub fn translation(&self) -> Vec3 {
        self.0.translation()
    }

    /// Returns the world rotation.
    pub fn rotation(&self) -> Quat {
        self.0.rotation()
    }

    /// Returns whether the simulation holds `entity` elsewhere than its author placed it.
    ///
    /// `false` within 5 mm and a tenth of a degree, measured in the world, and
    /// for an entity nothing simulates. An entity with no authored place is moved.
    pub fn is_moved(world: &World, entity: EntityId) -> bool {
        let Some(pose) = world.get::<Self>(entity) else {
            return false;
        };
        let Some(authored) = world.get::<Transform>(entity) else {
            return true;
        };
        let parent = world
            .get::<Parent>(entity)
            .and_then(|parent| world.get::<GlobalTransform>(parent.0));
        let placed: AffineTransform = match parent {
            Some(parent) => (Mat4::from(parent.0) * authored.to_mat4()).into(),
            None => authored.to_mat4().into(),
        };
        let turn = placed.rotation().inverse() * pose.rotation();
        // Twice the arc sine of the imaginary part: an arc cosine of the real
        // part, near one, would lose a tenth of a degree to rounding.
        let sine = Vec3::new(turn.x, turn.y, turn.z).length().min(1.0);
        pose.translation().distance(placed.translation()) > MOVED || 2.0 * sine.asin() > TURNED
    }
}

impl Default for SimulatedTransform {
    fn default() -> Self {
        Self(AffineTransform::IDENTITY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pose_is_a_move_once_past_what_settling_does() {
        let mut world = World::new();
        let up = Vec3::new(0.0, 1.0, 0.0);
        let resting = world.spawn(Transform::from_translation(up));
        assert!(
            !SimulatedTransform::is_moved(&world, resting),
            "unsimulated"
        );
        for (by, turned, moved) in [
            (0.002, 0.0, false),
            (0.006, 0.0, true),
            (0.0, 0.001, false),
            (0.0, 0.003, true),
        ] {
            let pose = SimulatedTransform::from_parts(
                up + Vec3::new(by, 0.0, 0.0),
                Quat::from_axis_angle(up, turned),
            );
            let _ = world.remove_component::<SimulatedTransform>(resting);
            world.add_component(resting, pose).expect("a live entity");
            let is_moved = SimulatedTransform::is_moved(&world, resting);
            assert_eq!(is_moved, moved, "by {by} m and {turned} rad");
        }
    }

    #[test]
    fn a_pose_without_an_authored_place_is_a_move() {
        let mut world = World::new();
        let entity = world.spawn(SimulatedTransform::default());
        assert!(SimulatedTransform::is_moved(&world, entity));
    }
}
