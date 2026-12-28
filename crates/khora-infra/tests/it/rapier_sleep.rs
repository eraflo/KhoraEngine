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

//! A body added asleep: left where it is until something touches it.

use khora_core::math::{Quat, Vec3};
use khora_core::physics::{
    BodyType, ColliderDesc, ColliderHandle, ColliderShape, PhysicsProvider, RigidBodyDesc,
    RigidBodyHandle,
};
use khora_infra::physics::rapier::RapierPhysicsWorld;

const DT: f32 = 1.0 / 60.0;
/// Half the edge of the crates.
const HALF: f32 = 0.3;

/// A body and its box, described again to the provider each frame.
struct Placed {
    body: RigidBodyHandle,
    body_desc: RigidBodyDesc,
    collider: ColliderHandle,
    collider_desc: ColliderDesc,
}

impl Placed {
    /// Adds a body, then the box of `half` extents that hangs from it.
    fn add(provider: &mut dyn PhysicsProvider, desc: RigidBodyDesc, half: Vec3) -> Self {
        let body = provider.add_body(desc.clone());
        let collider_desc = ColliderDesc {
            owner: None,
            parent_body: Some(body),
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            shape: ColliderShape::Box(half),
            active_events: false,
            friction: 0.5,
            restitution: 0.0,
            is_sensor: false,
            is_character: false,
        };
        let collider = provider.add_collider(collider_desc.clone());
        Self {
            body,
            body_desc: desc,
            collider,
            collider_desc,
        }
    }

    /// Describes the body again as the frame's sync does: it says how a body
    /// starts, which one already there does not read.
    fn sync(&self, provider: &mut dyn PhysicsProvider, asleep: bool) {
        provider.update_body_properties(
            self.body,
            RigidBodyDesc {
                asleep,
                ..self.body_desc.clone()
            },
        );
        provider.update_collider_properties(self.collider, self.collider_desc.clone());
    }
}

/// A body of `body_type` at `position`, still and awake.
fn body_at(body_type: BodyType, position: Vec3) -> RigidBodyDesc {
    RigidBodyDesc {
        position,
        rotation: Quat::IDENTITY,
        body_type,
        linear_velocity: Vec3::ZERO,
        angular_velocity: Vec3::ZERO,
        mass: 8.0,
        ccd_enabled: false,
        asleep: false,
    }
}

/// A static floor, its top face at y = 0.
fn floor(provider: &mut dyn PhysicsProvider) -> Placed {
    Placed::add(
        provider,
        body_at(BodyType::Static, Vec3::new(0.0, -0.5, 0.0)),
        Vec3::new(20.0, 0.5, 20.0),
    )
}

/// A dynamic crate at `position`, added `asleep` or not.
fn crate_at(provider: &mut dyn PhysicsProvider, position: Vec3, asleep: bool) -> Placed {
    Placed::add(
        provider,
        RigidBodyDesc {
            asleep,
            ..body_at(BodyType::Dynamic, position)
        },
        Vec3::new(HALF, HALF, HALF),
    )
}

/// A crate added asleep on the floor is neither simulated nor moved, step
/// after step, though the sync describes it again before each.
#[test]
fn a_body_added_asleep_stays_asleep_and_still() {
    let mut world = RapierPhysicsWorld::default();
    let provider: &mut dyn PhysicsProvider = &mut world;
    let floor = floor(provider);
    let sleeper = crate_at(provider, Vec3::new(1.0, HALF, 0.0), true);
    let start = provider.get_body_transform(sleeper.body);
    assert!(
        provider.is_body_asleep(sleeper.body),
        "the body is awake once its collider is added"
    );

    for step in 1..=200 {
        floor.sync(provider, false);
        sleeper.sync(provider, false);
        provider.step(DT);
        assert!(
            provider.is_body_asleep(sleeper.body),
            "the body woke at step {step}, untouched"
        );
        assert_eq!(
            provider.get_body_transform(sleeper.body),
            start,
            "the body asleep moved at step {step}"
        );
    }
}

/// A crate asleep that another is thrown at wakes, and is pushed.
#[test]
fn a_body_added_asleep_wakes_when_something_hits_it() {
    let mut world = RapierPhysicsWorld::default();
    let provider: &mut dyn PhysicsProvider = &mut world;
    floor(provider);
    let sleeper = crate_at(provider, Vec3::new(1.0, HALF, 0.0), true);
    assert!(
        provider.is_body_asleep(sleeper.body),
        "premise: it is added asleep"
    );
    Placed::add(
        provider,
        RigidBodyDesc {
            linear_velocity: Vec3::new(8.0, 0.0, 0.0),
            ..body_at(BodyType::Dynamic, Vec3::new(-1.0, HALF, 0.0))
        },
        Vec3::new(HALF, HALF, HALF),
    );

    let mut woken = false;
    for _ in 0..60 {
        provider.step(DT);
        woken |= !provider.is_body_asleep(sleeper.body);
    }

    assert!(woken, "the crate hit never woke");
    let (at, _) = provider.get_body_transform(sleeper.body);
    assert!(at.x > 1.1, "the crate hit was not pushed: it is at {at:?}");
    assert!(at.y > HALF - 0.05, "the crate hit sank: it is at {at:?}");
}

/// A body falls asleep once it has rested a while, and not before; describing
/// it asleep as it falls does not stop it.
#[test]
fn a_falling_body_is_awake_until_it_has_come_to_rest() {
    let mut world = RapierPhysicsWorld::default();
    let provider: &mut dyn PhysicsProvider = &mut world;
    floor(provider);
    let falling = crate_at(provider, Vec3::new(0.0, 3.0, 0.0), false);

    for step in 1..=20 {
        falling.sync(provider, true);
        provider.step(DT);
        assert!(
            !provider.is_body_asleep(falling.body),
            "the body is asleep at step {step} of its fall"
        );
    }
    let (at, _) = provider.get_body_transform(falling.body);
    assert!(at.y < 2.9, "the body does not fall: it is at {at:?}");

    for _ in 0..400 {
        provider.step(DT);
    }
    assert!(
        provider.is_body_asleep(falling.body),
        "the body lies on the floor since long, and is still simulated"
    );
}
