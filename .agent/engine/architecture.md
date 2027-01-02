# Khora Engine — Architecture Brief (engine profile)

Dense reference for AI agents. Full narrative in [`../../docs/src/concepts/clad.md`](../../docs/src/concepts/clad.md).

- Document — Khora Architecture Brief v3.0
- Status — Active

---

## 1 — CLAD layers

```
SAA (the why)                       CLAD (the how)
─────────────────────────           ──────────────────────────
Dynamic Context Core (DCC)          khora-control
GORNA Protocol + arbiter            khora-control (protocol types in khora-core)
Intelligent Subsystem Agents        khora-agents (the one LaneAgent) + khora-lanes (families)
Adaptive Game Data Flows (AGDF)     khora-data (CRPECS, Flows, residencies)
Semantic Interfaces & Contracts     khora-core
I/O Services + trust boundary       khora-io
Observability & Telemetry           khora-telemetry
Hardware & OS Interaction           khora-infra
```

CLAD is the **command path** of a frame:

```
Control ──► Agent ──► Lane ──► Data (via typed Views)
       envelope  chooses a row   reads bus / writes deck
```

```
Pass A — Substrate (Scheduler):   DataSystem invariants → Flows (and HostViews) publish Views into the LaneBus
Pass B — CLAD descent:            lend allocations → swap staged layers → wake agents for events →
                                  run each family's installed layer at its place, in waves
                                  (LaneInputs from bus/deck/runtime → Lane::record → LaneOutputs)
Pass C — I/O boundary (Engine):   submit the FrameGraph's passes; Maintenance DataSystems drain the OutputDeck
```

The Substrate Pass (`khora-control/src/substrate/`) is the Data layer maintaining and projecting itself,
called by the scheduler because it owns the tick. **Only agents compete for the frame budget**; AGDF
(data layout adaptation, `khora-data/src/ecs/layout/`) self-optimises inside `khora-data` and is only
observed by the DCC. Detail: `docs/src/concepts/the-frame.md`, `agdf.md`, `change-detection.md`.

## 2 — Tiers: who may depend on whom

- Respect the CLAD dependency graph; dependencies flow **downward only**. Each
  tier may depend on anything above it and nothing below:

  | Tier | Crates | Depends on |
  |---|---|---|
  | floor | `khora-core`, `khora-macros` | nothing |
  | on the floor | `khora-data`, `khora-control`, `khora-script`, `khora-telemetry`, `khora-infra`, `khora-tool-ui`, `khora-testkit` (a dev-dependency only) | core (+ `macros` for data/script, + `data` for control) |
  | middle | `khora-io`, `khora-lanes` | core, data, script, telemetry / core, macros (the lane derives), data, script |
  | strategists | `khora-agents` | core, data, lanes, script (control, io, infra, telemetry as dev-dependencies, for tests) |
  | façade | `khora-sdk` | agents, control, core, data, infra, io, lanes, telemetry |
  | apps | `khora-editor`, `khora-hub`, `khora-runtime`, `sandbox` | sdk (+ `tool-ui` for editor and hub) |

  The two easy to get backwards: **`khora-agents` never depends on `khora-infra`**
  (agents reach backends through core traits in the `Runtime`), and
  **`khora-infra` depends on `khora-core` only** — it is a floor
  tenant, not a top layer. Never introduce a cycle. `xtask/tests/crate_graph.rs` (`CLAD_TIERS`,
  `every_crate_stays_in_its_clad_tier`) enforces the table; a new crate is placed here and there first.

## 2b — Bricks: every piece of engine work has one

- **Every piece of engine work has one brick**, registered as the table says — never wired by hand in engine code:

  | The piece… | Brick | Registered by |
  |---|---|---|
  | reads the World to build per-frame data | **Flow** → a View on the `LaneBus` (`khora-data/src/flow/`) | `register_flow!` |
  | writes the World | **DataSystem** (`khora-data/src/ecs/systems/`) | `inventory::submit!{ DataSystemRegistration { … } }` |
  | makes an asset usable on a device, across frames | **Residency** (trait `khora-core/src/residency/`, residencies `khora-data/src/residency/`) | `register_residency!` |
  | talks to a device or a library | **Backend** behind a `khora-core` trait (`khora-infra`) | the app's bootstrap closure, else the SDK's default (`khora-sdk/src/engine/defaults.rs`) |
  | lasts, without quality levels | **Service** (`AssetService`, `SerializationService`, …) | the SDK's boot (`khora-sdk/src/engine/runtime_entries.rs`); an app's own in `EngineApp::provide` |
  | is the per-frame work of one behaviour | **Lane** (`khora-lanes/src/<family>/`) | listed in its family's `register_agent!` |
  | defines the outputs its behaviours share | **Family** (`LaneFamily`, `<family>/family.rs`) | one `register_agent!` in `<family>/registration.rs` |
  | orders GPU work | **Pass slot** (`PassSlot`) | `register_pass!` (`khora-data/src/render/frame_graph.rs`) |
  | carries a CPU result to a later phase | **Deck slot** | a `#[deck]` output of a family |
  | is a value the game keeps outside its world, saved with it | **Save section** (`SaveSection`, `khora-data/src/scene/save/sections/`) | `register_save_section!` |
  | is a new sort of asset, with files and a value of its own | **Asset kind** (`register_asset_kind!`; how-to `docs/src/how-to/add-an-asset-kind.md`) | its registrations alone: `AssetValueRegistration`, `DecoderRegistration`, `register_asset_ref!`, a residency if a device reads it |
  | decodes an asset file | **Decoder** (`AssetDecoder<A>`, `khora-io/src/asset/decoding/decoders/`) | `inventory::submit!{ DecoderRegistration { … } }` |

  An agent is never where glue goes: there is no per-domain agent code.

- Abstract traits live in `khora-core`. Concrete backends live in per-backend subfolders under `khora-infra` (`graphics/wgpu/`, `physics/rapier/`, `audio/cpal/`, `ui/taffy/`, …).
- Change a `khora-core` trait only when you also update every downstream implementation.
- Keep GPU resources behind abstract IDs (`TextureId`, `BufferId`, `PipelineId`). Never expose raw wgpu handles in public APIs.
- **Lanes MUST consume Views from the `LaneBus`** (`khora-core/src/lane/plumbing/bus.rs`), never the World. Flows (`khora-data/src/flow/`) and the host's `HostViews` (`khora-core/src/lane/plumbing/host_views.rs`: Views set by the app, such as the editor's grid and gizmos) are the only producers of those Views.
- **Adapt the HOW, never the WHAT.** Automatic adaptation (DCC / GORNA / `Flow` / AGDF) changes only *representation* — strategy, quality, memory layout. It MUST NEVER change *game semantics* (which components an entity has, simulation-observable behavior).
- **Structural mutations are forbidden inside Lanes.** Representation-only layout changes (AGDF, e.g. SoA↔AoSoA) belong to the data layer's self-maintenance; Flows are **read-only projectors**. Semantic structural change (attach/detach gameplay components) is developer-authored — opt-in policy, `DataSystem` invariants, or explicit editor/script actions.
- **The DCC decides how much; the agent decides how.** Per epoch the DCC lends each agent an **envelope** (time per device, memory) — never a row, a developer's pin aside; the agent chooses the row whose price fits, and reports after every run. The DCC's thread never touches an agent: allocations are lent at a frame start by the scheduler.
- **Agents stay strategists.** A family's lane runs as a **layer** installed at the family's **place** (its phase and pass, `khora-core/src/agent/layer/`); the scheduler runs it every frame without the agent, and wakes the agent only for an event (`Wake`). The agent then prepares a new layer beside the installed one, swapped in at a frame start at the same place, or reinstates one kept. No per-frame state, no owning a Flow, no buffering outputs. The descent is `Control → Agent → Lane → Data`.
- **The arbiter plans, the shield checks.** Each GORNA round, proposers (`Greedy`, the Q-RAM pass; `Exact`, a bounded branch-and-bound) plan the rows, the `Shield` refuses a plan that breaks a frame constraint or a policy, and the best plan kept is the `Decision` (`khora-control/src/gorna/arbiter/`). A new proposer goes behind the shield, never around it.

## 2c — Crates

| Crate | Responsibility |
|---|---|
| `khora-core` | Traits and contracts: the lane contract (`Lane`, `LaneFamily`, `LaneInputs`/`LaneOutputs`, `Level`, `Cost`) and its plumbing (`LaneBus`, `OutputDeck`, `HostViews`, `Reserve`); `Agent`, `AgentRegistration` + `register_agent!` + `RegisteredAgent`, `Place`/`Layer`/`Wake`, `Activation`; the GORNA protocol types; `Residency`; backend traits; math; `Runtime`, `EngineContext`. |
| `khora-macros` | `#[derive(Component)]`, `#[derive(LaneInputs)]` / `#[derive(LaneOutputs)]`, `#[ergon_fn]`. |
| `khora-data` | CRPECS (`World`, storage, queries, change detection, AGDF layout), components, Flows, DataSystems, residencies, the frame graph and `register_pass!`, persistence (`scene/`). |
| `khora-control` | `DccService`, GORNA (rounds, the arbiter, the cost book), the frame governor, the `ExecutionScheduler` (lending, layers, waves, background pool), the Substrate dispatcher. |
| `khora-script` | Ergon: lexer, parser, checker, bytecode, VM, resume tiers. |
| `khora-telemetry` | `TelemetryService`, metrics, monitors. |
| `khora-infra` | Default backends: wgpu (`WgpuRenderSystem`, `OffscreenRenderSystem`, `WgpuDevice`, `WgpuPipelineSystem` + the `.wgsl` tree), winit, Rapier, CPAL + `DefaultMixBus`, Taffy, text (Parley + swash), monitors. |
| `khora-tool-ui` | The tools' design system (editor and hub); never reached by the SDK. |
| `khora-testkit` | The doubles the tests share (`FakeGpu`, `FakePipelines`); a dev-dependency only. |
| `khora-io` | `AssetService`, decoders, VFS, packs (signed), the trust boundary (`trust/`), `SerializationService`, `SceneLoadHub`, `GameSaveHub`, the project script compiler. |
| `khora-lanes` | One folder per family: its `LaneFamily`, its lanes, its `registration.rs`. |
| `khora-agents` | `LaneAgent` (`lane_agent/`) and the boot that builds one per registration (`registered_agent.rs`). |
| `khora-sdk` | The only public API for games: `EngineApp`, `GameWorld`, `Vessel`, `run_winit`/`run_default`, `prelude`. |
| `khora-editor`, `khora-hub`, `khora-runtime` | Apps on the SDK: the editor, the project launcher, the stamped player. |

## 3 — Trait map

| Trait | Defined in (`khora-core/src/` unless named) | Implemented by |
|---|---|---|
| `Lane` | `lane/contract/lane.rs` | every lane in khora-lanes |
| `LaneFamily` | `lane/contract/family.rs` | one per family folder (`AudioFamily`, `RenderFamily`, …) |
| `LaneInputs` / `LaneOutputs` | `lane/contract/io/` | `#[derive(LaneInputs)]` / `#[derive(LaneOutputs)]` |
| `PassSlot` | `lane/contract/io/pass.rs` | the pass slots, ordered by `register_pass!` |
| `Agent` | `agent/mod.rs` | `LaneAgent` only (xtask `only_lane_agent_implements_agent`) |
| `Residency` | `residency/mod.rs` | `MeshOnGpu`, `TextureOnGpu`, `MaterialOnGpu`, `ImageOnGpu` (`khora-data/src/residency/`) |
| `RenderSystem`, `GraphicsDevice`, `PipelineSystem` | `renderer/traits/` | `WgpuRenderSystem` and `OffscreenRenderSystem`, `WgpuDevice`, `WgpuPipelineSystem` |
| `PhysicsProvider` | `physics/mod.rs` | `RapierPhysicsWorld` |
| `AudioDevice`, `AudioMixBus` | `audio/` | `CpalAudioDevice`, `DefaultMixBus` |
| `LayoutSystem` | `ui/layout.rs` | `TaffyLayoutSystem` |
| `Stored` | `asset/stored.rs` | every type an `Assets<T>` / `AssetHandle<T>` holds |
| `Asset` (kind), `LocalSource` | `asset/mod.rs`, `asset/sources/local_source.rs` (`NoLocalSource`: `asset/sources/no_local_source.rs`) | `Mesh`, `Box<dyn Material>`, `CpuTexture`, `Font`, `SoundData`, `StampAsset`; local sources `ProceduralMesh`, `InlineMaterial`, `NoLocalSource` |
| `SavedLocalSource<A>` | `khora-data/src/assets/saved_local_source.rs` | `ProceduralMesh`, `InlineMaterial`, `NoLocalSource` |
| `Component` | `khora-data/src/ecs/component.rs` | `#[derive(Component)]` |
| `Flow` | `khora-data/src/flow/mod.rs` | `RenderFlow`, `ShadowFlow`, `PhysicsFlow`, `AudioFlow`, `UiFlow`, `ScriptFlow`, `ReservationFlow`, `StampCatalogFlow` |
| `AssetDecoder<A>` | `khora-io/src/asset/decoding/decoder.rs` | one per format in `khora-io/src/asset/decoding/decoders/` |

## 4 — Standard components

`Transform`, `GlobalTransform`, `Camera`, `Light`, `AssetRef<Mesh>`, `AssetRef<Box<dyn Material>>`, `RigidBody`, `Collider`,
`AudioSource`, `AudioListener`, `Parent`/`Children`, `Name`, `Tag`, `Imprint` (imprint root →
stamp link, `ToolAuthored`), and the UI set (`UiTransform`, `UiColor`, `UiText`,
`UiImage`, `UiBorder`). Each carries a `SemanticDomain` and a `ComponentProvenance`. A behavior is not a
Rust component: its script declares `Guard` (authored) and its state companion `Guard#state` (`Runtime` +
`resumable` — kept by game saves, never by scenes), registered while the engine runs.

## 5 — Critical file locations

| Area | Path |
|---|---|
| Lane contract / plumbing | `crates/khora-core/src/lane/` — `contract/` (`lane.rs`, `family.rs`, `level.rs`, `cost.rs`, `guard.rs`, `erased.rs`, `io/`), `plumbing/` (`bus.rs`, `deck.rs`, `host_views.rs`, `reserve.rs`, `staging.rs`, `lease.rs`) |
| Agent trait / registration / layers | `crates/khora-core/src/agent/` — `mod.rs`, `registration.rs` (`register_agent!`, `check_registrations`, `RegisteredAgent`), `background_checks.rs`, `contention.rs`, `activation.rs`, `layer/` (`Place`, `Layer`, `Wake`) |
| GORNA protocol types | `crates/khora-core/src/agent/gorna/` (`protocol.rs`, `offer.rs`, `report.rs`, `frame_report.rs`) |
| Families and lanes | `crates/khora-lanes/src/{audio,loading,physics,render,script,shadows,skybox,ui,overlay/{grid,wireframe,gizmo}}/` — `family.rs`, its lanes, `registration.rs` |
| `LaneAgent` / boot | `crates/khora-agents/src/lane_agent/` (`mod.rs`, `choice.rs`, `quotes.rs`, `layer.rs`, `wake.rs`), `crates/khora-agents/src/registered_agent.rs` |
| Residency | trait `crates/khora-core/src/residency/mod.rs`; `register_residency!` and the residencies `crates/khora-data/src/residency/` |
| ECS (CRPECS) / layout learner | `crates/khora-data/src/ecs/` (`world/`, `storage.rs`, `soa.rs`, `query/`, `layout/`) |
| Components | `crates/khora-data/src/ecs/components/` |
| Flows / DataSystems | `crates/khora-data/src/flow/`, `crates/khora-data/src/ecs/systems/` |
| Pass slots / frame graph | `crates/khora-data/src/render/frame_graph.rs` |
| Persistence | `crates/khora-data/src/scene/`, `crates/khora-core/src/ecs/persistent_id.rs`, `crates/khora-io/src/serialization.rs` |
| DCC / GORNA / arbiter / governor | `crates/khora-control/src/dcc_service/`, `gorna/` (`arbiter/`, `admission.rs`, `share.rs`, `cost_book.rs`), `governor/mod.rs` |
| Scheduler | `crates/khora-control/src/scheduler/` (`frame.rs`, `lending.rs`, `layers.rs`, `execution.rs`, `background.rs`), `worker_pool.rs` |
| Substrate dispatcher | `crates/khora-control/src/substrate/` |
| Shaders | `crates/khora-infra/src/graphics/shader/shaders/` (`pipelines/`, `lib/`), composed by `crates/khora-infra/src/graphics/wgpu/pipeline_system/mod.rs` |
| wgpu backend | `crates/khora-infra/src/graphics/wgpu/` (`system/`, `device/`) |
| Rapier / CPAL / Taffy | `crates/khora-infra/src/{physics/rapier,audio/cpal,ui/taffy}/` |
| Trust boundary / signed packs | `crates/khora-io/src/trust/`, `crates/khora-io/src/asset/packs/signing.rs`, `crates/khora-sdk/src/game_seal.rs` |
| SDK entry / boot | `crates/khora-sdk/src/` (`lib.rs`, `game_world/`, `vessel.rs`, `traits.rs`, `engine/`) |
| Sandbox app | `examples/sandbox/src/` |

## 6 — Engine lifecycle

```
run_winit::<W, MyApp>(bootstrap)
  └─ window (hidden) → MyApp::new() → bootstrap(window, runtime, …)   ← the app installs its backends
  └─ engine services + DCC; Arc<Activation> knows every registered family
  └─ MyApp::setup(world, runtime) → MyApp::provide(runtime)
  └─ registered_agents() checked together (check_registrations), one LaneAgent each, every family on
Per frame: drain_inputs → run_app_update (activation.settle(), Boundary, app.update)
           → begin_render_frame → run_scheduler → end_render_frame → run_maintenance
```

The engine has no mode: families are switched with `Activation::{activate, deactivate}`, settled at the
next frame boundary; a DataSystem or Flow doing a family's work declares `Role::Serves(family)` and is
skipped while it is off. Slow startup work (project index, scene loads, script compiles) is filed by
ticket and done by the `loading` family off the frame. Detail: `docs/src/concepts/the-frame.md`.

## 7 — Agents and families

```rust
pub trait Agent: Send + Sync {
    fn id(&self) -> AgentId;
    fn offer(&mut self, request: &OfferRequest) -> Offer;                 // every row, priced
    fn apply(&mut self, epoch: Epoch, envelope: Option<&Envelope>,
             pin: Option<StrategyId>, allowed: Option<&[StrategyId]>);    // choose the row that fits
    fn withdraw(&mut self) {}                                             // a family switched back on
    fn report(&self) -> Report;                                           // row, measured, done, health, stalled
    fn place(&self) -> Arc<Mutex<Place>>;                                 // where its layer runs
    fn wake(&mut self, why: &[Wake], place: &mut Place, ctx: &mut EngineContext<'_>) {}
    fn execution_timing(&self) -> ExecutionTiming { .. }                  // one phase, default OUTPUT
    fn contention(&self) -> Contention { .. }                            // derived from the lanes' I/O
}
```

No `execute`: the scheduler runs each family's installed layer at its place every frame and wakes the
agent only for an event. A fixed-step family's step lives at its place (`Place::fixed_step`). The only
implementor is `LaneAgent`, built from a family's registration.

| Family (`AgentId`) | Phase | Importance | Lanes / levels |
|---|---|---|---|
| `renderer` | OUTPUT | Critical | `SimpleUnlitLane` "unlit" (LowPower) / `LitForwardLane` "lit forward" (Balanced, default) / `ForwardPlusLane` "forward+" (HighPerformance) |
| `shadows` | OBSERVE | Important | `ShadowsLane`: "low-res shadows" (LowPower) / "medium shadows" (Balanced) / "standard shadows" (HighPerformance) |
| `grid`, `wireframe`, `gizmo` | OUTPUT, after `renderer` | Optional | `GridLane`, `WireframeLane`, `GizmoLane` |
| `skybox` | OUTPUT, after `renderer` | Important | `SkyboxLane` |
| `physics` | TRANSFORM | Critical | `StandardPhysicsLane`, one level, `Exact`; fixed step |
| `ui` | OUTPUT | Important | `UiLane` |
| `audio` | TRANSFORM | Important | `SpatialMixingLane`: 8 / 32 / 128 voices |
| `script` | TRANSFORM | Critical | `BudgetedScriptLane`: "critical" (LowPower) / "whole" (Balanced, default), `Exact` |
| `loading` | BACKGROUND | Optional | `RushLane` "rush" (HighPerformance, default) / `PacedLane` "paced" (Balanced), `Exact` |

---

*End of architecture brief.*
