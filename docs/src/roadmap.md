# Roadmap

The phased development plan for Khora. Six phases, multi-year horizon.

- Document — Khora Roadmap v1.1
- Status — Living
- Date — December 2026

---

## Contents

- What comes next

1. Phase 1 — Foundational architecture
2. Phase 2 — Scene, assets, basic capabilities
3. Phase 3 — The adaptive core
4. Phase 4 — Tooling, usability, scripting
5. Phase 5 — Advanced intelligence
6. Phase 6 — Native physics
7. Closed milestones (historical)

---

## What comes next

The phases below group the work by subject. This is the order it is done in:
each step stands on the ones before it.

1. **Close the asset pipeline.** One way to declare a kind of asset, for the
   engine and for a game
   ([How-to: add an asset kind](./how-to/add-an-asset-kind.md)).
2. **A round of bug fixes** in the base: audio, UI images, game saves.
3. **The core of the ECS.** One row per semantic domain, and markers put on and
   taken off without moving their entity ([Data and the ECS](./concepts/ecs.md)).
4. **Layered saves, then stamps with parameters.** A save becomes a sheet laid
   over the scene, and a stamp is given knobs each of its imprints can turn.
   Between the two, a pass over the code itself: simpler where it can be,
   tidier, and faster where a profile says so.
5. **Ergon.** Scripts become a kind of asset like the others; then enums, a
   complete `await`, sounds and input bindings from a script.
6. **A trial game** in `examples/sandbox`, all its gameplay in Ergon: the real
   load the design has not met yet.
7. **The SDK, a UI system, then a new editor** built with it. Undo, the material
   editor and the DCC panels come with that editor.

Skeletal animation, networking and XR come after, unless the trial game needs one
of them sooner.

---

## 01 — Phase 1 — Foundational architecture

**Goal:** Establish the complete, decoupled CLAD crate structure and render a basic scene through the SDK.

**Status:** Complete.

With the successful abstraction of command recording and submission, the core architectural goals for the foundational phase are met. The engine is fully decoupled from the rendering backend — wgpu is *one* implementation, not *the* implementation.

## 02 — Phase 2 — Scene, assets, basic capabilities

**Goal:** Build out the necessary features to represent and interact with a game world, starting with the implementation of CRPECS.

### Architecture refactoring — **done**

`khora-lanes` holds one folder per family — `audio`, `loading`, `physics`,
`render`, `script`, `shadows`, `skybox`, `ui` and the three overlays — each with
its lanes and its registration. Asset decoders are services under
`khora-io::asset::decoders`; ECS compaction is maintenance in
`khora-data::ecs::systems`. Neither had a per-frame strategy to negotiate, which
is what a `Lane` is for. Kept below for the reasoning.

- ~~**Lift `asset_lane` and `ecs_lane` out of the Lane abstraction.**~~ Per the *Agent vs Service* rule, a `Lane` is a strategy variant an agent picks under GORNA negotiation. Asset decoders (glTF, OBJ, WAV, Symphonia, texture, font, pack) and ECS compaction have no per-frame strategies to negotiate — they are on-demand or fixed maintenance work. They should expose their behavior through the existing service surfaces (`AssetService`, `EcsMaintenance`) rather than implement `Lane`. Targets:
  - Replace `AssetDecoder<A>` *lane* implementations with plain `AssetDecoder<A>` services registered in `DecoderRegistry`. The `AssetDecoder<A>` trait already exists in `khora-lanes` without a `Lane` bound — finish moving the decoders to use it cleanly and drop the lane scaffolding.
  - Move `CompactionLane` work directly into `EcsMaintenance::tick`, deleting the lane wrapper. Maintenance is already not an agent (see [ECS](./concepts/ecs.md) §08); the lane wrapper is residual.

### Rendering capabilities, physics, animation, AI
- #101 Implement Skeletal Animation System
- #162 Implement SkinnedMesh ComputeLane
- #104 Implement Basic AI System (placeholder behaviors, simple state machine)

## 03 — Phase 3 — The adaptive core

**Goal:** Implement the magic of Khora — the DCC, ISAs, and GORNA — proving the SAA concept.

### Intelligent Subsystem Agents v1
- #176 Evolve `AssetAgent` into a full ISA (depends on #174) — superseded: asset decoding is a service, and off-frame loading is the `loading` family
- #83 Refactor a second subsystem as ISA v0.1

## 04 — Phase 4 — Tooling, usability, scripting

**Goal:** Make the engine usable and debuggable by humans. Build the editor, provide observability tools, integrate scripting.

### Editor GUI, observability, UI
- #52 Choose and integrate a GUI library
- #53 Create the editor layout
- #54 Implement the render viewport
- #55 Implement the scene hierarchy panel
- #56 Implement the inspector panel (basic components)
- #57 Implement the performance / context visualization panel
- #58 Implement basic Play / Stop mode
- #77 Visualize the full context model in the editor debug panel
- #102 Implement the in-engine UI system
- #164 Implement `UiRenderLane` (the lane is `UiLane` today)
- #165 Implement a Decision Tracer for DCC / GORNA in the editor
- #166 Implement a timeline scrubber for the context visualization panel

### Editor polish, networking, manual control
- #175 Real-time asset database for the editor (depends on #41)
- ~~#177 `DeltaSerializationLane` for game saves and undo / redo (depends on #45)~~ —
  game saves shipped as deltas, through a service rather than a lane; see
  [Persistence](#persistence--done-and-not-the-way-it-was-written). Undo/redo stays
  with #69
- #66 Implement an asset browser (depends on #175)
- #67 Implement a material editor
- #68 Implement gizmos
- #167 Implement an `EditorGizmo` `RenderLane`
- #69 Implement undo / redo
- #70 Implement editor panels for fine-grained system control
- #103 Implement a basic networking system

### Scripting v1 — **done, and not the way it was written**

The item said *evaluate and choose a scripting language*. The evaluation
concluded that none of the candidates could be told to stop: Lua's debug hooks
and Wasmtime's fuel interrupt, but interruption is an error path in both, and a
budget needs stopping to be ordinary. So Khora has its own — **Ergon**
([concept page](./concepts/scripting/index.md), `khora-script`).

- ~~#168 Evaluate and choose a scripting language~~ — evaluated, none fit; see above
- ~~#169 Implement scripting backend and bindings~~ — lexer, parser, bytecode, VM,
  persistent field arena, native functions, `#[ergon_type]`, and a single
  table-driven value bridge
- ~~#170 Make the scripting VM an ISA (`ScriptAgent`)~~ — negotiates a time
  budget, converts it to fuel at a measured rate, defers whole behaviors rather
  than thinning every one
- ~~Hot-reload~~ — an edited module recompiles and live instances keep their
  fields, matched by name. A body suspended mid-way (by fuel or an `await`)
  resumes in the edited code in tiers — exactly, unchanged, rebuilt at the same
  named sites, or restarted from its member's entry — and is abandoned only
  when none holds, with `OnResumeFailed` telling the behavior so. A load from a
  save goes through the same tiers ([Ergon reference](./reference/ergon.md))
- ~~Lifecycle~~ — `OnSpawn`, `OnDespawn`, `OnLoad` (once, when an instance is
  restored from a save), recorded in the save rather than inferred; and scripts
  run only while the scripting family is on — the editor switches it off while
  editing

**Open:** the mini-game in `examples/sandbox` with all gameplay in Ergon, and the
`criterion` bench that goes with it (1000 behaviors under 0.5 ms). Both are what
will tell us whether the design pays under real load rather than in tests.

### Persistence — **done, and not the way it was written**

#177 imagined a `DeltaSerializationLane`. A save has no per-frame strategy to
negotiate, so it is a service — `SerializationService` — and the redesign went
further than deltas. See [Serialization](./concepts/serialization.md) and
[Scenes and game saves](./concepts/saves.md).

- ~~Scene records~~ — a scene is written page by page, components and fields by
  name, entities by `PersistentId`, and loaded atomically: a file that cannot be
  loaded leaves the world untouched. The `SerializationGoal` picks the encoding,
  never the contents
- ~~Schema evolution~~ — renames declared with `formerly`, removals with
  `RetiredComponent`, and every adaptation a load makes listed in its
  `LoadReport`. Files in the older scene format are refused by version; the
  one-time upgrade tool that converted them has run and been removed
- ~~Fast loads~~ — `FastestLoad` writes a schema-bound positional snapshot,
  refused whole by any build whose schema differs
- ~~Game saves~~ — a save holds what the game changed against its scene, plus the
  runtime state declared `resumable`; loading is a three-way merge, so an edit to
  the scene since the save reaches every value the game left alone
- ~~Stamp links~~ — an imprint stays linked to its stamp and is saved as the
  link plus its overrides; a stamp edit reaches every field an imprint did not
  override ([Stamps](./concepts/stamps.md))
- ~~Overrides in the inspector~~ — the editor shows which fields of an imprint
  override its stamp, and reverts or applies them

### Maturation, optimization, packaging
- #94 Extensive performance profiling and optimization
- #95 Documentation overhaul (including SAA concepts)
- #96 Build and packaging for target platforms

### API ergonomics and developer experience
- #173 Implement a fluent API for entity creation

## 05 — Phase 5 — Advanced intelligence

**Goal:** Build upon the stable SAA foundation to explore next-generation features.

### Advanced adaptivity (AGDF, contracts)

AGDF ships in three layers and two are in. See [AGDF](./concepts/agdf.md) for
what each means.

- ~~#90 Investigate Adaptive Game Data Flow (AGDF) feasibility and design~~ — L1
  (observe and advise) and L2 (the field-SoA substrate) are delivered
- #91 **L3 — online repack.** The frontier, deliberately deferred. The work:
  connect the two vocabularies that are still disjoint (the advisor's
  `LayoutRecommendation` and the registry's `LayoutPolicy` — `set_layout` has no
  caller today), implement `AoSoA`, and migrate a populated column live without
  breaking in-flight queries. The mini-game supplies the real load that is
  missing to measure whether it pays.
- #292 **GPU time in the reports.** The whole frame graph is timed on the GPU
  and reaches the frame's report, so a GPU-bound frame counts in the critical
  path and in the GPU's load; the render rows are still costed on their CPU time
  alone. The work left: timestamps around each submitted pass, read back a frame
  or two late, into each drawing lane's report.
- #89 Design semantic interfaces and contracts v1
- #92 Explore using specialized hardware (ML cores)
- #129 Metrics system advanced features (labels, histograms, export)

### DCC v2 — developer guidance and control
- #93 Implement more sophisticated DCC heuristics, potentially ML-based decision model
- #171 Implement engine adaptation modes (Learning, Stable, Manual)
- #172 Implement developer hints and constraints system (`PriorityVolume`)

### Core XR integration
- #59 Integrate OpenXR SDK and bindings
- #60 Implement XR instance / session / space management
- #61 Integrate the graphics API with XR
- #62 Implement stereo rendering path
- #63 Implement head and controller tracking
- #64 Integrate XR performance metrics
- #65 Display a basic scene in VR with performance overlay

## 06 — Phase 6 — Native physics

**Goal:** Replace the third-party solver with a native Khora solver implementing cutting-edge physical simulation research.

### Pillar 1 — unified simulation, MPM
- **Unified simulation (MLS-MPM).** Implement *MLS-MPM: Moving Least Squares Material Point Method* for unified simulation of snow, sand, and fluids. Target: pure algorithmic interaction between disparate materials.
- **Sparse volume physics (NanoVDB).** Integrate NanoVDB (OpenVDB) for GPU-accelerated sparse volume simulation (fire, smoke, large-scale explosions).

### Pillar 2 — robust constraints and collision
- **Incremental Potential Contact (IPC).** Integrate *Incremental Potential Contact* (Li et al. 2020) to guarantee intersection-free and inversion-free simulation. Focus: eliminating clipping in soft-bodies and high-speed collisions.
- **Stable constraints (XPBD and ADMM).** Combine XPBD for stability with ADMM optimization for complex hard constraints and heterogeneous materials.

### Pillar 3 — soft-body and Gaussian dynamics
- **High-speed soft bodies (Projective Dynamics).** Study Projective Dynamics for real-time muscle and flesh simulation with implicit stability.
- **Differentiable and Gaussian physics.** Explore PhysGaussian and DiffTaichi for physics-integrated Gaussian splatting and differentiable simulation.

### Pillar 4 — intelligent characters and neural simulation
- **Learning-based character motion (DeepMimic).** Research DeepMimic for physics-based character animation using reinforcement learning.
- **Graph network simulation.** Analysis of *Learning to Simulate Complex Physics with Graph Networks* (DeepMind) for complex particle-based interactions.

### Implementation and transition

**Started.** `khora-infra/src/physics/khora/` holds an incremental AABB BVH
(broad phase), a narrow phase and an impulse solver, sitting beside the Rapier
backend where a choice between the two can eventually be made. It does **not**
implement `PhysicsProvider` yet — nothing stitches the three stages into a world
the engine can step, and Rapier is what runs. It is also almost entirely
untested, which is the near-term risk on this pillar.

- Implement Custom Khora-Solver v1 (rigid body + XPBD core)
- Transition `PhysicsAgent` and lanes to the native solver (since 2026-11, the `physics` family)
- Performance match and exceed against the previous third-party backend

---

## 07 — Closed milestones (historical)

### Core foundation and basic window
- #1 Setup Project Structure and Cargo Workspace
- #2 Implement Core Math Library (Vec3, Mat4, Quat) — design for DOD / potential AGDF
- #3 Choose and Integrate a Windowing Library
- #4 Implement Basic Input System
- #5 Create Main Application Loop Structure
- #6 Display Empty Window with Basic Stats (FPS, memory)
- #7 Setup Basic Logging and Event System
- #8 Define Project Coding Standards and Formatting
- #18 Design Core Engine Interfaces and Message Passing (thinking about ISAs and DCC)
- #19 Implement Foundational Performance Monitoring Hooks (CPU timers)
- #20 Implement Basic Memory Allocation Tracking

### Rendering primitives and ISA scaffolding
- #31 Choose and Integrate a Graphics API Wrapper
- #32 Design Rendering Interface as a potential ISA
- #33 Implement Graphics Device Abstraction
- #34 Implement Swapchain Management
- #35 Implement Basic Shader System
- #36 Implement Basic Buffer / Texture Management (track VRAM usage)
- #37 Implement GPU Performance Monitoring Hooks (timestamps)
- #110 Implement Robust Graphics Backend Selection (Vulkan / DX12 / GL fallback)
- #118 Implement Basic Rendering Pipeline System
- #121 Develop Custom Bitflags Macro for Internal Engine Use
- #123 Implement Core Metrics System Backend v1 (in-memory)
- #124 Integrate VRAM Tracking into Core Metrics System
- #125 Integrate System RAM Tracking into Core Metrics System
- #38 Render a Single Triangle / Quad with Performance Timings
- #135 Advanced GPU Performance and Resize Heuristics
- #140 Implement Basic Command Recording and Submission

### Scene representation, assets, data focus
- #39 Define Khora's ECS Architecture
- #154 Implement Core ECS Data Structures (CRPECS v1)
- #155 Implement Basic Entity Lifecycle (CRPECS v1)
- #156 Implement Native Queries (CRPECS v1)
- #40 Implement Scene Hierarchy and Transform System (depends on #156)
- #41 Design Asset System with VFS and Define Core Structs
- #174 Implement VFS Packfile Builder and Runtime (depends on #41)
- #42 Implement Texture Loading and Management (depends on #174)
- #43 Implement Mesh Loading and Management (depends on #174)
- #44 Render Loaded Static Model with Basic Materials (depends on #40, #42, #43)
- #157 Implement Component Removal and Basic Garbage Collection (CRPECS v1)
- #45 Implement Basic Scene Serialization
- #99 Implement Basic Audio System (playback and management)

### Rendering capabilities, physics, animation, strategies
- #159 Implement `SimpleUnlit` `RenderLane`
- #46 Implement Camera System and Uniforms
- #47 Implement Material System
- #48 Implement Basic Lighting Models (track shader complexity / perf)
- #160 Implement `Forward+ Lighting` `RenderLane`
- #49 Implement Depth Buffering
- #50 Explore Alternative Rendering Paths and Strategies (Forward vs Deferred concept)
- #158 Implement Transversal Queries (CRPECS v1)
- #100 Implement Basic Physics System (integration and collision detection) (depends on #40)
- #161 Define and Implement Core `PhysicsLanes` (broadphase, solver)

### ISA v1 and basic adaptation
- #75 Design Initial ISA Interface Contract v0.1
- #76 Refactor one subsystem to partially implement ISA v0.1 (`RenderAgent` Base)
- #78 Implement Multiple Strategies for one key ISA (`RenderAgent`: Unlit, LitForward, ForwardPlus, Auto)
- #79 Refine ISA Interface Contract (Agent trait: negotiate, apply_budget, report_status — superseded in 2026-11 by `offer` / `apply` / `report`)
- #80 Implement DCC Heuristics Engine v1 (9 heuristics in khora-control)
- #81 Implement DCC Command System to trigger ISA Strategy Switches (`GornaArbitrator` → `apply_budget` flow; `apply` since 2026-11)
- #82 Demonstrate Automatic Renderer Strategy Switching (Auto mode + GORNA negotiation, 16 tests)
- #224 Implement `RenderLane` Resource Ownership (pipelines, buffers, bind groups; proper `on_shutdown`)
- #225 Implement Light Uniform Buffer System (`UniformRingBuffer` in khora-core, persistent GPU ring buffers for camera / lighting uniforms)

### GORNA v1
- #84 Design GORNA Protocol
- #85 Implement Resource Budgeting in DCC
- #86 Enhance ISAs to Estimate Resource Needs per Strategy (`estimate_cost` + VRAM-aware negotiate)
- #88 Demonstrate Dynamic Resource Re-allocation under Load

### DCC v1 — awareness
- #71 Design DCC Architecture
- #72 Implement DCC Core Service
- #73 Integrate Performance / Resource Metrics Collection into DCC
- #74 Implement Game State Monitoring Hook into DCC
- #128 DCC v1 Integration with Core Metrics System (`MetricStore`, `RingBuffer`, `GpuReport` ingestion)
- #163 Make CRPECS Garbage Collector an ISA
- #116 Evaluate Abstraction for Windowing / Platform System

---

## What is not on this roadmap

Two things shipped in 2026 that no issue number anticipated, because they came
out of the work rather than the plan:

- **A reusable channel**, not an event bus. Four places had independently grown
  a queue with a cursor and a drop policy. `Channel<T>` in `khora-core::event`
  is the one of them, with two axes and nothing else: how a reader reads
  (cursor or destructive take) and what happens when it is full.
- **Component provenance.** `SemanticDomain` says who *consumes* a component;
  `ComponentProvenance` says who may *write* it — `Authored`, `ToolAuthored`,
  `Derived`, `Runtime`. It is what stopped the physics writeback from
  overwriting a designer's transform, and what keeps a simulated pose out of a
  scene file without a line of filtering.

---

*This roadmap reflects the current plan. Items move through Open → In Progress →
Closed. The set of phases is stable; the contents within each phase grow as work
continues. Where an item shipped differently from how it was written, the
original text is kept struck through — a plan that quietly rewrites its own
history teaches nothing.*
