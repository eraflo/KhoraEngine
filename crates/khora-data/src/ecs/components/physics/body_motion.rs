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

//! [`BodyMotion`]: what a body is doing, as opposed to what it was told to start doing.
//!
//! See the book: concepts/physics.md, "Who owns a pose".

use khora_core::ecs::entity::EntityId;
use khora_core::math::Vec3;
use khora_macros::Component;

use super::{BodyOrigin, RigidBody};
use crate::ecs::{Simulated, SimulatedTransform, World};

/// The speed under which a body is still, in metres and in radians per second.
const STILL: f32 = 0.01;

/// The velocity a body currently has, as the physics provider reports it.
///
/// Runtime state, absent from a scene; a game save keeps it where play has
/// something to resume. Present only while something simulates the entity. The velocity an author gives is `RigidBody::initial_velocity`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Component)]
#[component(domain = Physics, provenance = Runtime, resumable = BodyMotion::is_resumed)]
pub struct BodyMotion {
    /// The linear velocity, in metres per second.
    pub linear: Vec3,
    /// The angular velocity, in radians per second about each axis.
    pub angular: Vec3,
    /// Whether the body is at rest, still until something touches it.
    pub asleep: bool,
}

impl BodyMotion {
    /// Returns whether `entity`'s body would not come back as it is without its motion.
    ///
    /// It moves, the simulation carried it elsewhere, or its author starts it
    /// with a velocity: read back without its motion, it would be thrown again. Not
    /// when that motion is of a body another was just put in the place of.
    pub fn is_resumed(world: &World, entity: EntityId) -> bool {
        let is_replaced = world.get::<RigidBody>(entity).is_some_and(|body| {
            let is_new =
                body.origin == BodyOrigin::Made || world.get::<Simulated>(entity).is_some();
            body.handle.is_none() && is_new
        });
        if is_replaced {
            return false;
        }
        let moves = world.get::<Self>(entity).is_some_and(|motion| {
            motion.linear.length() > STILL || motion.angular.length() > STILL
        });
        let started = world.get::<RigidBody>(entity).is_some_and(|body| {
            body.initial_velocity != Vec3::ZERO || body.initial_angular_velocity != Vec3::ZERO
        });
        moves || started || SimulatedTransform::is_moved(world, entity)
    }
}
