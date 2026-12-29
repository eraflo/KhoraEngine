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

//! `PhysicsFlow` and the `physics_provider_sync` `DataSystem`.
//!
//! The flow publishes the physics statistics; the system registers the world's
//! bodies and colliders with the [`PhysicsProvider`] before the physics lane steps.

use crate::ecs::SystemContext;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use khora_core::ecs::entity::EntityId;
use khora_core::lane::OutputDeck;
use khora_core::math::{Quat, Vec3};
use khora_core::physics::{
    ColliderDesc, ColliderHandle, ColliderShape, PhysicsProvider, RigidBodyDesc, RigidBodyHandle,
};
use khora_core::Runtime;

use crate::ecs::{
    ActiveEvents, BodyMotion, BodyOrigin, Camera, Collider, DataSystemRegistration,
    GlobalTransform, KinematicCharacterController, Parent, RigidBody, SemanticDomain, Simulated,
    Teleported, TickPhase, Without, World,
};
use crate::flow::{Flow, Selection};
use crate::register_flow;

pub use super::physics_step_result::PhysicsStepResult;

/// This frame's physics statistics, for telemetry and the editor, published
/// by [`PhysicsFlow`].
#[derive(Debug, Default, Clone)]
pub struct PhysicsView {
    /// Number of entities currently carrying an active `RigidBody`.
    pub active_bodies: usize,
    /// Number of entities whose `RigidBody` is stashed; the engine stashes none
    /// on its own.
    pub stashed_bodies: usize,
    /// World-space camera position used as the relevance anchor.
    pub camera_anchor: Option<Vec3>,
}

/// Publishes [`PhysicsView`], from the rigid bodies and the active camera.
///
/// Uncached: while the simulation runs, the provider sync and the writeback
/// move the Physics and Spatial epochs every frame, so a cache would never hit.
#[derive(Default)]
pub struct PhysicsFlow;

impl Flow for PhysicsFlow {
    type View = PhysicsView;

    const DOMAIN: SemanticDomain = SemanticDomain::Physics;
    const NAME: &'static str = "physics";
    const ROLE: crate::ecs::Role = crate::ecs::Role::Serves(khora_core::physics::PHYSICS);

    fn project(&self, world: &World, _sel: &Selection, _runtime: &Runtime) -> Self::View {
        let active_bodies = world.query::<&RigidBody>().count();
        PhysicsView {
            active_bodies,
            // Stashing a body would change the simulation: never automatic.
            stashed_bodies: 0,
            camera_anchor: active_camera_position(world),
        }
    }
}

register_flow!(PhysicsFlow);

/// Registers the world's bodies and colliders with the [`PhysicsProvider`]
/// before the physics lane steps it.
///
/// A `DataSystem` rather than part of the Flow: it writes the handles back into
/// the components.
fn physics_provider_sync(
    world: &mut World,
    runtime: &Runtime,
    _deck: &mut OutputDeck,
    ctx: SystemContext,
) {
    if world.returned_at() > ctx.since {
        // The provider's bodies went on since the photo: none is where the world has it.
        forget_handles(world, &Held::default());
    }
    let Some(provider_arc) = runtime
        .backends
        .get::<Arc<Mutex<Box<dyn PhysicsProvider>>>>()
    else {
        return;
    };
    let provider_arc = provider_arc.clone();
    let mut guard = match provider_arc.lock() {
        Ok(g) => g,
        Err(e) => {
            log::error!("physics_provider_sync: provider mutex poisoned: {}", e);
            return;
        }
    };
    sync_to_provider(world, guard.as_mut());
}

inventory::submit! {
    DataSystemRegistration {
        name: "physics_provider_sync",
        phase: TickPhase::PreExtract,
        run: physics_provider_sync,
        order_hint: 0,
        runs_after: &[],
        observes: &[],
        role: crate::ecs::Role::Serves(khora_core::physics::PHYSICS),
    }
}

/// The bodies and colliders a provider holds.
#[derive(Default)]
struct Held {
    bodies: HashSet<RigidBodyHandle>,
    colliders: HashSet<ColliderHandle>,
}

impl Held {
    fn by(provider: &dyn PhysicsProvider) -> Self {
        Self {
            bodies: provider.get_all_bodies().into_iter().collect(),
            colliders: provider.get_all_colliders().into_iter().collect(),
        }
    }
}

/// Takes off every body and collider the handle it has of one that `held` does not hold.
///
/// Each is then made again where it stands, going on as a loaded one does. That is all of
/// them in a world gone back to a photo, and those of a zone put back once its bodies left.
fn forget_handles(world: &mut World, held: &Held) {
    let mut made = Vec::new();
    for (entity, mut body) in world.query_mut::<(EntityId, &mut RigidBody)>() {
        if body
            .handle
            .is_some_and(|handle| !held.bodies.contains(&handle))
        {
            body.handle = None;
            body.origin = BodyOrigin::Read;
            made.push(entity);
        }
    }
    for mut collider in world.query_mut::<&mut Collider>() {
        let handle = collider.handle;
        if handle.is_some_and(|handle| !held.colliders.contains(&handle)) {
            collider.handle = None;
        }
    }
    for entity in made {
        let _ = world.remove_component::<Simulated>(entity);
    }
}

fn active_camera_position(world: &World) -> Option<Vec3> {
    for (camera, transform) in world.query::<(&Camera, &GlobalTransform)>() {
        if camera.is_active {
            return Some(transform.0.translation());
        }
    }
    None
}

/// Adds or updates every `RigidBody` and `Collider` with `provider`, and
/// removes what no entity holds.
///
/// Each new handle is written into its component, where the
/// `physics_world_writeback` `DataSystem` finds it.
fn sync_to_provider(world: &mut World, provider: &mut dyn PhysicsProvider) {
    let held = Held::by(provider);
    forget_handles(world, &held);
    let mut active_bodies = HashSet::new();
    let mut active_colliders = HashSet::new();

    let rb_map = sync_rigid_bodies(world, provider, &mut active_bodies);
    sync_colliders(world, provider, &mut active_colliders, &rb_map);
    cleanup_orphans(provider, held, &active_bodies, &active_colliders);
}

fn sync_rigid_bodies(
    world: &mut World,
    provider: &mut dyn PhysicsProvider,
    active_bodies: &mut HashSet<RigidBodyHandle>,
) -> HashMap<EntityId, RigidBodyHandle> {
    let mut rb_map = HashMap::new();

    // Collected before the mutable query, and cleared after it: the marker is
    // good for the one frame in which it was raised.
    let teleported: HashSet<EntityId> = world
        .query::<(EntityId, &Teleported)>()
        .map(|(entity, _)| entity)
        .collect();

    // What a loaded body was doing when its game was saved: it goes on from there,
    // instead of from its authored start. One put in its place starts anew.
    let resumed: HashMap<EntityId, BodyMotion> = world
        .query::<(EntityId, &RigidBody, &BodyMotion, Without<Simulated>)>()
        .filter(|(_, body, _, _)| body.handle.is_none() && body.origin == BodyOrigin::Read)
        .map(|(entity, _, motion, _)| (entity, *motion))
        .collect();
    let mut added = Vec::new();

    let query = world.query_mut::<(EntityId, &GlobalTransform, &mut RigidBody)>();

    for (entity_id, transform, mut rb) in query {
        let current_pos = transform.0.translation();
        let current_rot = transform.0.rotation();

        let motion = resumed.get(&entity_id).copied().unwrap_or(BodyMotion {
            linear: rb.initial_velocity,
            angular: rb.initial_angular_velocity,
            asleep: false,
        });
        let desc = RigidBodyDesc {
            position: current_pos,
            rotation: current_rot,
            body_type: rb.body_type,
            linear_velocity: motion.linear,
            angular_velocity: motion.angular,
            mass: rb.mass,
            ccd_enabled: rb.ccd_enabled,
            asleep: motion.asleep,
        };

        let handle = if let Some(handle) = rb.handle {
            // Told, not guessed: whoever moves an entity marks it, and the
            // marker is cleared below so the body is not dragged back to its
            // authored pose every frame after. See the book:
            // concepts/physics.md, "Moving something is declared, not inferred".
            if teleported.contains(&entity_id) {
                provider.set_body_transform(handle, current_pos, current_rot);
            }
            provider.update_body_properties(handle, desc);
            handle
        } else {
            let h = provider.add_body(desc);
            rb.handle = Some(h);
            added.push(entity_id);
            h
        };

        rb_map.insert(entity_id, handle);
        active_bodies.insert(handle);
    }
    for entity in added {
        let _ = world.add_component(entity, Simulated);
    }
    for entity in &teleported {
        let _ = world.remove_component::<Teleported>(*entity);
    }

    rb_map
}

fn sync_colliders(
    world: &mut World,
    provider: &mut dyn PhysicsProvider,
    active_colliders: &mut HashSet<ColliderHandle>,
    rb_map: &HashMap<EntityId, RigidBodyHandle>,
) {
    let mut parent_map = HashMap::new();
    for (id, parent) in world.query::<(EntityId, &Parent)>() {
        parent_map.insert(id, parent.0);
    }

    let mut parent_transforms = HashMap::new();
    for (id, gt) in world.query::<(EntityId, &GlobalTransform)>() {
        parent_transforms.insert(id, *gt);
    }

    let mut active_events = HashSet::new();
    for (id, _) in world.query::<(EntityId, &ActiveEvents)>() {
        active_events.insert(id);
    }

    let mut characters = HashSet::new();
    for (id, _) in world.query::<(EntityId, &KinematicCharacterController)>() {
        characters.insert(id);
    }

    let query = world.query_mut::<(EntityId, &mut Collider, &GlobalTransform)>();
    for (entity_id, mut collider, transform) in query {
        let is_active = active_events.contains(&entity_id);

        let mut desc = build_collider_desc(
            entity_id,
            transform,
            &collider,
            &parent_map,
            &parent_transforms,
            is_active,
            rb_map,
        );
        // The controller moves the collider itself; a body, if the entity has
        // one too, is what the solver moves, and that collider is the body's.
        desc.is_character = characters.contains(&entity_id) && desc.parent_body.is_none();

        let handle = if let Some(handle) = collider.handle {
            provider.update_collider_properties(handle, desc);
            handle
        } else {
            let h = provider.add_collider(desc);
            collider.handle = Some(h);
            h
        };

        active_colliders.insert(handle);
    }
}

fn build_collider_desc(
    entity_id: EntityId,
    transform: &GlobalTransform,
    collider: &Collider,
    parent_map: &HashMap<EntityId, EntityId>,
    parent_transforms: &HashMap<EntityId, GlobalTransform>,
    active_events: bool,
    rb_map: &HashMap<EntityId, RigidBodyHandle>,
) -> ColliderDesc {
    let (parent_handle, parent_id) = find_parent_body(entity_id, parent_map, rb_map);

    // An attached collider is described in its body's frame: the provider
    // reads the pose as the offset from the body.
    let (pos, rot) = match parent_id {
        // Centred on the body it belongs to.
        Some(body_id) if body_id == entity_id => (Vec3::ZERO, Quat::IDENTITY),
        // On a descendant: the rigid offset from the body. Rotations are read
        // scale-free and the offset in world units, because the provider's
        // body carries no scale for a scaled ancestor to leak into.
        Some(body_id) => match parent_transforms.get(&body_id) {
            Some(body) => {
                let to_body = body.0.rotation().inverse();
                (
                    to_body * (transform.0.translation() - body.0.translation()),
                    to_body * transform.0.rotation(),
                )
            }
            None => (Vec3::ZERO, Quat::IDENTITY),
        },
        // No body: a standalone collider lives in the world.
        None => (transform.0.translation(), transform.0.rotation()),
    };

    ColliderDesc {
        // The entity travels with the collider into the backend, so a contact
        // can name who touched whom without anything here keeping an index of
        // handles in step with the world.
        owner: Some(entity_id),
        parent_body: parent_handle,
        position: pos,
        rotation: rot,
        shape: scaled_shape(&collider.shape, transform.0.scale()),
        active_events,
        friction: collider.friction,
        restitution: collider.restitution,
        is_sensor: collider.is_sensor,
        is_character: false,
    }
}

/// Returns an authored shape at the size the entity is drawn at.
///
/// The shape is in the entity's local units, like its mesh. A box scales per
/// axis; a sphere and a capsule's round section stay round, taking the largest
/// scale that reaches them. A skewing scale is read axis by axis, and a mirror
/// changes nothing.
fn scaled_shape(shape: &ColliderShape, s: Vec3) -> ColliderShape {
    match shape {
        ColliderShape::Box(half) => {
            ColliderShape::Box(Vec3::new(half.x * s.x, half.y * s.y, half.z * s.z))
        }
        ColliderShape::Sphere(radius) => ColliderShape::Sphere(radius * s.max_element()),
        ColliderShape::Capsule(half_height, radius) => {
            ColliderShape::Capsule(half_height * s.y, radius * s.x.max(s.z))
        }
    }
}

/// Returns the body nearest `entity_id` among it and its ancestors, and the
/// entity holding it.
fn find_parent_body(
    entity_id: EntityId,
    parent_map: &HashMap<EntityId, EntityId>,
    rb_map: &HashMap<EntityId, RigidBodyHandle>,
) -> (Option<RigidBodyHandle>, Option<EntityId>) {
    let mut curr = entity_id;
    loop {
        if let Some(h) = rb_map.get(&curr) {
            return (Some(*h), Some(curr));
        }
        if let Some(p) = parent_map.get(&curr) {
            curr = *p;
        } else {
            break;
        }
    }
    (None, None)
}

/// Removes from `provider` what it held before this frame's bodies and no entity has.
fn cleanup_orphans(
    provider: &mut dyn PhysicsProvider,
    held: Held,
    active_bodies: &HashSet<RigidBodyHandle>,
    active_colliders: &HashSet<ColliderHandle>,
) {
    for h in held.bodies {
        if !active_bodies.contains(&h) {
            provider.remove_body(h);
        }
    }
    for h in held.colliders {
        if !active_colliders.contains(&h) {
            provider.remove_collider(h);
        }
    }
}
