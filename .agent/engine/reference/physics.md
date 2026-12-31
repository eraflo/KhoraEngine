# Physics — reference

Domain knowledge for Khora physics. Consulted during Research (dispatch the `codebase-*` subagents to
apply it to concrete files). Follow [`../RULES.md`](../RULES.md) §6 (subsystem boundaries).

## Scope
Rigid-body dynamics, colliders and shapes, joints/constraints, CCD, broadphase/solver tuning,
ECS↔physics synchronization.

## Key files
- Trait: `crates/khora-core/src/physics/` (`PhysicsProvider`, `BodyType`, `ColliderShape`).
- Backends, one subfolder each: `crates/khora-infra/src/physics/rapier/` (`RapierPhysicsWorld`,
  `conversions.rs`) — the one the engine runs; and `crates/khora-infra/src/physics/khora/` — an
  in-house broad phase, narrow phase and impulse solver that **does not implement `PhysicsProvider`
  yet** and is wired to nothing. Deliberate future work, not abandoned code.
- Lanes: `crates/khora-lanes/src/physics/` (`StandardPhysicsLane`, one level; `PhysicsFamily` is `Exact`).
  Registration: `crates/khora-lanes/src/physics/registration.rs` (TRANSFORM, `fixed_step`).
- Components / flow: `crates/khora-data/src/ecs/components/physics/`, `crates/khora-data/src/flow/physics.rs`.

## Hard rules
- A handle the provider does not hold (a zone put back whole after its bodies left, a world gone back) is taken off by the
  sync (`forget_handles`), and the body made again from its pose and `BodyMotion`. Never write a handle kept elsewhere.
- Route physics through `PhysicsProvider` + the physics lane, which locks the provider (`#[locked]`) and
  steps it, reading no View: `physics_provider_sync` (`PreExtract`) feeds the provider, `physics_world_writeback`
  (`Maintenance`) writes the deck's `PhysicsStepResult` back. **Never** call Rapier outside `khora-infra`.
- The `physics` family (`Exact`, one level) is run by the one `LaneAgent` — no per-frame state, no agent code. The physics
  step is the game's `physics.step` (`PhysicsSettings`), held at the family's place (`Place::fixed_step`);
  it is never a GORNA lever, since the simulation's result depends on it.
- Distance-based detach/reattach of `RigidBody` is **semantic** (changes the simulation) → it is an opt-in,
  developer-authored `DataSystem`, never automatic AGDF.
- Convert math at the boundary via `conversions.rs`; engine-side math is `khora_core::math`.

## Who writes a pose

`ComponentProvenance` decides, across three components:

- `Transform` (`Authored`) — what a human, a tool or game code declared. Serialized.
- `SimulatedTransform` (`Runtime`, `resumable = SimulatedTransform::is_moved`) — the **world** pose the provider
  reports. Never in a scene; in a game save once more than 5 mm or 0.1° from the authored pose (contacts settle 1–2 mm). Never
  composed with a parent. `transform_propagation` prefers it unless the entity is `Teleported`.
- `BodyMotion` (`Runtime`, `resumable = BodyMotion::is_resumed`) — the velocity the body *has*, and `asleep`; a body
  added for an entity that holds one starts from it (`flow/physics.rs::sync_rigid_bodies`), as opposed to `RigidBody::initial_velocity`
  (`Authored`), which is applied once at creation. Only a loaded body resumes: one put in another's place has the `Simulated`
  marker (`Derived`, put by the sync, removed by `physics_release`) or `RigidBody::origin == Made` (skipped field), and starts
  from `initial_velocity`; `is_resumed` refuses its old motion by the same rule.
  A save loaded over another level or stamps than it was written over has every `asleep` false (`khora-data/src/scene/save/ground.rs`).

A collider attached to a body is described **in its body's frame**: `ColliderDesc.position/rotation`
is the offset from `parent_body` (zero for a collider on the body's own entity), the world pose only
for a collider with no body. The Rapier backend writes it with `set_position_wrt_parent`, never
`set_position`, which would overwrite the world pose the solver derives from the body (a world pose
for an attached collider puts the shape at twice its distance from the origin). Rotations are read with `AffineTransform::rotation()`, which strips scale;
`Quaternion::from_rotation_matrix` wants an orthonormal basis. A simulated entity keeps its authored
scale: `transform_propagation` sizes the simulated pose as the hierarchy would.

A released entity is handed back **where it is**. An entity is simulated while it has a `RigidBody`,
or a `KinematicCharacterController` with a `Collider`; once neither holds, the `physics_release`
DataSystem (`PostSimulation`, after `transform_propagation`) rewrites its `Transform` to the pose it is
drawn at (in its parent's frame, the mirror where its author put it) and removes `SimulatedTransform`
and `BodyMotion`. Under a parent scaled unevenly, a child turned against the parent's axes keeps its
place and turn but takes the sheared shape any such child has — no `Transform` can express the
unsheared one. This is
the one write of `Transform` the physics makes — once, at a release an author caused. Snapping back to
the authored pose would send every crate a stash/re-attach system detaches back to its spawn; keeping
the simulated pose left released entities frozen, deaf to their `Transform` and their parent. A
character moves on from its `GlobalTransform` (what its collider was synced to), so a declared move of
a character sticks.

## What a `Collider` sends

- **Surface.** `Collider.friction` / `restitution` are the surface; there is no separate material
  component (a shared material *asset* would be a feature of its own).
- **Shape in local units.** `Collider.shape` is scaled by the entity's world scale before it reaches
  the provider (`ColliderDesc.shape` is world-size): a box per axis, a sphere by its largest axis, a
  capsule's half-height by y and radius by max(x, z). The backend replaces the shape when it differs,
  so a rescale or an edited shape takes effect next frame.
- **Sensor.** `Collider.is_sensor` reports `Started`/`Stopped` on the collision channel — always, with
  or without `ActiveEvents` — and never pushes: Rapier sensor, density 0 (adds no mass), and the
  character controller's query excludes sensors. A sensor also sees kinematic bodies, but **not** fixed
  pairs: a trigger placed against the floor or overlapping another trigger reports nothing at spawn.
- **Character.** `ColliderDesc.is_character` marks the collider of a `KinematicCharacterController`
  with no body. Rapier counts a bodiless collider as fixed, like the level, so the character's collider
  asks for fixed pairs itself — that is how a trigger sees a character.
- **Sleep.** The backend compares a collider's state through a shared borrow and takes it mutably only
  when something differs: in Rapier, `get_mut` alone marks a collider modified and keeps its body
  awake, so a per-frame sync that always took it mutably meant nothing ever slept. Rapier flags no
  change for a new friction or restitution, so the backend wakes the collider's body and its contact
  partners itself.
- **Resized in contact.** Rapier 0.32 keeps a pair's contact points across `set_shape` (it resets the
  pair's workspace, not its manifolds), so a body resting on the ground and grown in place stayed sunk.
  The backend replaces a collider that holds contact points instead of resizing it: the engine handle
  keeps naming it (an alias table in `RapierPhysicsWorld`), and the step that re-finds its contacts
  drops the `Stopped`/`Started` the swap raises with what it still touches. Rapier-specific; the
  in-house physics engine will not need it.

Moving something is **declared**, not inferred: whoever moves an entity adds the `Teleported` marker,
and the sync consumes and removes it. No threshold on the difference can infer it: drift, a parent
frame, a sub-step overshoot and a real teleport all make the two values differ.

## Skills
- [`add-a-lane`](../skills/add-a-lane/SKILL.md) — add a physics lane / strategy.
- [`add-a-component`](../skills/add-a-component/SKILL.md) — add a physics component.
- [`debug-frame`](../skills/debug-frame/SKILL.md) · [`run-the-engine`](../skills/run-the-engine/SKILL.md) · [`build-and-test`](../skills/build-and-test/SKILL.md).
