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

//! A game's physics as a test runs it: a world, a real Rapier provider and
//! the physics agent, frame by frame.

use std::sync::{Arc, Mutex};

use khora_agents::lane_agent::LaneAgent;
use khora_core::ecs::entity::EntityId;
use khora_core::event::Channel;
use khora_core::math::{Mat4, Quat, Vec3};
use khora_core::physics::{Collision, CollisionKind};
use khora_core::Runtime;
use khora_data::ecs::{
    BodyMotion, Collider, GlobalTransform, KinematicCharacterController, RigidBody,
    SimulatedTransform, Teleported, Transform, World,
};
use khora_infra::physics::rapier::RapierPhysicsWorld;

use super::fixtures::{physics_runtime, SharedProvider};
use crate::families::{agent_of, run_once};

/// Crate edge, in metres.
pub const SIZE: f32 = 0.6;
/// Half a crate edge: where a crate resting on the ground has its centre.
pub const HALF: f32 = SIZE * 0.5;
/// The name the rig reads the collision channel under.
const READER: &str = "physics_rig";

/// A world, a Rapier provider, the physics agent, and every contact
/// the collision channel carried so far.
pub struct Rig {
    /// The game's world.
    pub world: World,
    /// The simulation, empty until the first frame.
    pub provider: SharedProvider,
    runtime: Arc<Runtime>,
    agent: LaneAgent,
    collisions: Channel<Collision>,
    contacts: Vec<Collision>,
}

impl Rig {
    /// Starts a game in an empty world.
    pub fn new() -> Self {
        Self::of(World::new())
    }

    /// Starts a game in `world`, nothing of it simulated yet.
    pub fn of(world: World) -> Self {
        let provider: SharedProvider =
            Arc::new(Mutex::new(Box::new(RapierPhysicsWorld::default())));
        let collisions = khora_core::physics::collision_channel();
        let runtime = {
            let mut runtime = physics_runtime(&provider);
            runtime.resources.insert(collisions.clone());
            Arc::new(runtime)
        };
        let agent = agent_of("physics");
        Self {
            world,
            provider,
            runtime,
            agent,
            collisions,
            contacts: Vec::new(),
        }
    }

    /// One full frame, in the order `EngineCore::run_app_update` runs it:
    /// `PreSimulation`, `PostSimulation` (transform propagation), `PreExtract`
    /// (provider sync) data systems → Substrate-Pass flows → the agent with its
    /// own contention (provider step) → Maintenance (write-back, collision
    /// dispatch). The contacts the channel received are kept.
    pub fn frame(&mut self) {
        use khora_control::substrate;
        use khora_core::lane::LaneBus;

        let mut bus = LaneBus::new();
        let mut deck = khora_core::lane::OutputDeck::new();
        for phase in [
            khora_data::ecs::TickPhase::PreSimulation,
            khora_data::ecs::TickPhase::PostSimulation,
            khora_data::ecs::TickPhase::PreExtract,
        ] {
            substrate::run_data_systems(&mut self.world, &self.runtime, &mut deck, phase);
        }
        substrate::run_flows(&mut self.world, &mut bus, &self.runtime);

        run_once(&mut self.agent, &self.runtime, &bus, &mut deck);

        substrate::run_data_systems(
            &mut self.world,
            &self.runtime,
            &mut deck,
            khora_data::ecs::TickPhase::Maintenance,
        );

        self.contacts.extend(self.collisions.read_for(READER));
    }

    pub fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame();
        }
    }

    /// Spawns an entity the way `Vessel::at` does: the authored `Transform`,
    /// the `GlobalTransform` it composes to, a body and a collider.
    pub fn spawn_body(
        &mut self,
        transform: Transform,
        body: RigidBody,
        collider: Collider,
    ) -> EntityId {
        let global = GlobalTransform::new(transform.to_mat4());
        self.world.spawn((transform, global, body, collider))
    }

    /// A collider with no body: it lives in the world where it is drawn.
    pub fn spawn_standalone(&mut self, transform: Transform, collider: Collider) -> EntityId {
        let global = GlobalTransform::new(transform.to_mat4());
        self.world.spawn((transform, global, collider))
    }

    /// The static ground box: 80 × 1 × 80 m, top face at y = 0.
    pub fn spawn_ground(&mut self) -> EntityId {
        self.spawn_ground_with(Collider::new_box(Vec3::new(40.0, 0.5, 40.0)))
    }

    /// The ground box with the collider given.
    pub fn spawn_ground_with(&mut self, collider: Collider) -> EntityId {
        self.spawn_body(
            Transform::from_translation(Vec3::new(0.0, -0.5, 0.0)),
            RigidBody::new_static(),
            collider,
        )
    }

    /// A 0.6 m, 8 kg crate centred at `at`.
    pub fn spawn_crate(&mut self, at: Vec3) -> EntityId {
        self.spawn_body(
            Transform::from_translation(at),
            RigidBody::new_dynamic(8.0),
            Collider::new_box(Vec3::new(HALF, HALF, HALF)),
        )
    }

    /// A character: a kinematic character controller and a 0.6 m box collider,
    /// no rigid body, centred at `at`.
    pub fn spawn_character(&mut self, at: Vec3) -> EntityId {
        let placed = Transform::from_translation(at);
        self.world.spawn((
            placed,
            GlobalTransform::new(placed.to_mat4()),
            KinematicCharacterController::default(),
            Collider::new_box(Vec3::new(HALF, HALF, HALF)),
        ))
    }

    /// Asks a character to move by `step` this frame.
    pub fn walk(&mut self, character: EntityId, step: Vec3) {
        self.world
            .get_mut::<KinematicCharacterController>(character)
            .expect("a character has a controller")
            .desired_translation = step;
    }

    /// Runs `frames` frames, asking the character to move by `step` in each.
    pub fn walk_for(&mut self, character: EntityId, step: Vec3, frames: usize) {
        for _ in 0..frames {
            self.walk(character, step);
            self.frame();
        }
    }

    /// Where the simulation put an entity this frame.
    pub fn pose(&self, entity: EntityId) -> (Vec3, Quat) {
        let pose = self
            .world
            .get::<SimulatedTransform>(entity)
            .expect("a dynamic body is simulated, so it has a simulated pose");
        (pose.translation(), pose.rotation())
    }

    /// How fast a simulated body moves, as the write-back last observed it.
    pub fn velocity(&self, entity: EntityId) -> Vec3 {
        self.world
            .get::<BodyMotion>(entity)
            .expect("a simulated body has a motion")
            .linear
    }

    /// The world matrix the entity is drawn with.
    pub fn drawn(&self, entity: EntityId) -> Mat4 {
        Mat4::from(
            self.world
                .get::<GlobalTransform>(entity)
                .expect("the entity has a world pose")
                .0,
        )
    }

    /// Where the entity is drawn.
    pub fn drawn_at(&self, entity: EntityId) -> Vec3 {
        self.world
            .get::<GlobalTransform>(entity)
            .expect("the entity has a world pose")
            .0
            .translation()
    }

    /// Sets an entity's `Transform` the way a script or a gizmo moves it: the
    /// new placement, and the marker that says it was moved.
    pub fn teleport(&mut self, entity: EntityId, to: Transform) {
        *self
            .world
            .get_mut::<Transform>(entity)
            .expect("the entity has a Transform") = to;
        self.world
            .add_component(entity, Teleported)
            .expect("an entity can be marked as moved");
    }

    pub fn collider_mut(&mut self, entity: EntityId) -> &mut Collider {
        self.world
            .get_mut::<Collider>(entity)
            .expect("the entity has a collider")
            .into_inner()
    }

    /// The kinds of every contact reported between `a` and `b`, in order.
    pub fn contacts_between(&self, a: EntityId, b: EntityId) -> Vec<CollisionKind> {
        self.contacts
            .iter()
            .filter(|c| (c.a == a && c.b == b) || (c.a == b && c.b == a))
            .map(|c| c.kind)
            .collect()
    }

    /// The first point a ray from `origin` along `direction` hits, if any.
    pub fn hit(&self, origin: Vec3, direction: Vec3) -> Option<Vec3> {
        let ray = khora_core::physics::Ray { origin, direction };
        self.provider
            .lock()
            .expect("provider mutex")
            .cast_ray(&ray, 40.0, true)
            .map(|hit| hit.position)
    }

    /// The height at which a ray cast straight down through `(x, z)` first
    /// hits a collider — where the solver believes a surface is.
    pub fn top_under(&self, x: f32, z: f32) -> Option<f32> {
        self.hit(Vec3::new(x, 20.0, z), Vec3::new(0.0, -1.0, 0.0))
            .map(|p| p.y)
    }

    /// The x at which a ray coming from +X along `(·, y, z)` first hits.
    pub fn side_x(&self, y: f32, z: f32) -> Option<f32> {
        self.hit(Vec3::new(20.0, y, z), Vec3::new(-1.0, 0.0, 0.0))
            .map(|p| p.x)
    }

    /// The z at which a ray coming from +Z along `(x, y, ·)` first hits.
    pub fn side_z(&self, x: f32, y: f32) -> Option<f32> {
        self.hit(Vec3::new(x, y, 20.0), Vec3::new(0.0, 0.0, -1.0))
            .map(|p| p.z)
    }
}

/// How far, in degrees, a body's up axis leans from world up.
pub fn tilt_degrees(rotation: Quat) -> f32 {
    let up = rotation.normalize() * Vec3::Y;
    up.normalize()
        .dot(Vec3::Y)
        .clamp(-1.0, 1.0)
        .acos()
        .to_degrees()
}

/// The largest element-wise difference between two matrices.
pub fn matrix_gap(a: Mat4, b: Mat4) -> f32 {
    let mut gap = 0.0f32;
    for i in 0..4 {
        for j in 0..4 {
            gap = gap.max((a.cols[i][j] - b.cols[i][j]).abs());
        }
    }
    gap
}

/// The angle, in degrees, of the rotation taking `a` to `b`.
pub fn angle_between_degrees(a: Quat, b: Quat) -> f32 {
    let dot = a.normalize().dot(b.normalize()).abs().min(1.0);
    (2.0 * dot.acos()).to_degrees()
}
