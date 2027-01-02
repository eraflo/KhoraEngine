# Control / GORNA — reference

Domain knowledge for Khora's control plane. Read before changing its crates. Follow [`../RULES.md`](../RULES.md) §3 and §5. Book:
`docs/src/concepts/gorna.md`, `the-frame.md`, `agents-and-lanes.md`.

## Scope
The DCC, GORNA as a protocol (offers, allocations, reports), the arbiter, the cost book and the frame
governor, adaptation modes, and the scheduler that lends envelopes and runs each family's layer.

## Key files
- Protocol types: `crates/khora-core/src/agent/gorna/` — `offer_request.rs`, `offer.rs`, `protocol.rs`
  (`Allocation`, `Envelope`, `Epoch`, `Trigger`, `Why`), `report.rs`, `frame_report.rs`, `decision_trace.rs`.
- DCC: `crates/khora-control/src/dcc_service/` (the decision thread `decision_loop.rs`, what it shares with
  the service `shared.rs`, epochs and triggers `epochs.rs`, what of the frame is lent and what waits for an
  epoch `governing.rs`, the cost models `forecast.rs`); situational `DccContext`
  `crates/khora-control/src/dcc_context.rs`.
- GORNA round: `crates/khora-control/src/gorna/` — `mod.rs` (`GornaArbitrator::allocate`, `reissue` for
  replay), `decided.rs` (the decision in force, by the id of each agent), `heard.rs` (what the last live round read), `round_request.rs` (all a round is asked: nothing of it stays for the next), `policies.rs` (the
  developer's modes and hints), `decide.rs`, `admission.rs` (the floors), `plan.rs`, `share.rs` (the slack, policies as envelope
  shapes), `units.rs`, `in_quotes.rs`, `cost_book.rs` (learnt corrections, profiles across runs).
- Arbiter: `crates/khora-control/src/gorna/arbiter/` — `Proposer`s (`greedy.rs` the Q-RAM pass, `exact.rs`
  a branch-and-bound under a node budget), `problem.rs` (what a round poses to them all, built once), `shield.rs` (refuses a plan that breaks a frame constraint or a
  policy), `mod.rs` (`Decision`: the best plan the shield kept).
- Frame governor: `crates/khora-control/src/governor/mod.rs`; the frame time is the host's `FrameReport`,
  measured by `khora-sdk`'s frame clock.
- Frame time aimed for: `crates/khora-control/src/frame_target/` — `Cadence` (whole periods of the display:
  the slowest of the app's `FrameTarget`, heat, battery, the machine), `MachinePace` (the machine's part).
- An agent is held once, with its name, timing and place (`crates/khora-control/src/held_agent.rs`, in the registry):
  the scheduler and the rounds name it without its lock.
- Scheduler: `crates/khora-control/src/scheduler/` — `clocks.rs` (the real, game and fixed clocks, given the
  time of each frame), `buffers.rs` (the deck and bus reused between frames), `lending.rs` (`lend_allocation` at the frame start),
  `layers.rs` (`swap_layers`, `wake_agents`), `roster.rs` (who runs, in which order), `execution.rs` + `waves.rs` (waves split on contention), `background.rs` (the `BACKGROUND` pool).
- Places and layers: `crates/khora-core/src/agent/layer/` (`Place`, `Layer`, `Wake`, `KEEP_EPOCHS`);
  `LaneAgent`'s side `crates/khora-agents/src/lane_agent/{choice,quotes,layer,wake}.rs`.

## Concepts
- **GORNA is a protocol** (`OfferRequest` → `Offer` → `Allocation` → `Report`): per epoch, each agent
  offers its rows (cost per device, quality from `Impact`, confidence, floor); the DCC admits the floors on
  the critical path, the arbiter plans the upgrades, and each agent is lent an **envelope** (time per device
  + memory). The agent chooses its row within it; replay lends recorded allocations.
- **Lanes are layers.** A family's `Place` holds the installed layer, the staged one and those kept. Frame
  order: lend → `swap_layers` (each place's `start_frame`) → after the bus, `wake_agents` → waves run each
  place's installed layer (`Place::run`). A family switched back on is `withdraw`n and lent only
  allocations taken after.
- **Adaptation modes** are envelope shapes: `Learning` (free), `Manual(row)` (a pin), `Stable` (keeps its
  envelope while it fits), `Bounded(min, max)` (allowed rows); a `Cap` hint is a ceiling.
- **Only agents bid**; the Data layer (AGDF) self-optimises and is only observed.
- **When a round opens** (`dcc_service/epochs.rs`): the first trigger raised waits for
  `min_epoch_ticks`; only `Safety` preempts it. `PolicyChanged` is raised when the developer's
  effective modes or hints (defaults left out) differ from those the last round read; one put back
  before its round opens is withdrawn (`Epochs::withdraw`), the trigger raised behind it kept.
  `Refresh` opens after `DccConfig::refresh_every_ticks` (100, 5 s at 20 Hz; 0 never) with no
  round, nothing waiting, no allocation waiting to be lent and no replay, and when a replay ends.
- **The GPU's load** is `FrameReport.busy.gpu` (the renderer's timestamps around the frame's
  passes, `RenderSystem::time_on_gpu`; raw, the SDK holding each timed frame's report until its own
  reading, `RenderStats::gpu_frame`) over the setpoint (`analysis::gpu_load`). After 10 frames in a
  row with no GPU time it is a monitor's `HardwareReport.gpu_load`, or `None` — never 0.
- **A `FrameReport` names its epoch**; the governor reads only frames of the epoch that lent its
  last change or later (or naming none), so a late GPU reading never counts after a lend.
- **The setpoint is `DccContext::setpoint`**, set each tick from the `Cadence`; nothing else holds a frame time
  (never write 16.66 ms: a threshold is a share of the setpoint). The SDK's window runner pushes the display's
  rate (`DccService::set_display_hz`); a changed cadence raises `Trigger::FrameTarget` and restarts the governor.
- **`MachinePace` gives a period back on the least path** (per device: `GornaArbitrator::least_path`,
  the round planned again at the lowest multiplier of a frame one period shorter, + the busy time less
  `planned_path`), never on the frames' margin: the governor fills whatever frame it is given.
- An `OfferRequest` carries no pressure: the heuristics reach the agent through its `target`.

## Hard rules
- The scheduler has no budget clock and skips no family for time; an `Optional` family that can give way offers a cheap row.
- The DCC lends envelopes and observes; it never chooses an agent's row (a developer pin aside) nor a data layout.
- A new planning strategy is a `Proposer` behind the `Shield`, never a path around it.
- A swap happens only at a frame start, at the family's place; no frame runs without a layer. Lock order:
  an agent's lock, then its place's — never the reverse.
- A panic in a run, a wake or a frame start fails that family alone; its wakes are handed back.

Trace `offer → allocate → decide → publish → lend_allocation → apply → wake_agents → Place::run → Report`.

## Concurrency
- Never use `std::thread::spawn` directly (clippy's `disallowed-methods`, `clippy.toml`; each exception carries an `#[expect]` with its reason). Concurrency goes through the DCC agent system. The DCC schedules; each family's place runs its layer (a `Lane`), the scheduler running it; agents only choose. **Exceptions:** (1) the DCC's own cold-path tick thread (`DccService::start` in `khora-control/src/dcc_service/decision_loop.rs`) — it *is* the concurrency authority this rule routes everything else through, spawned once at startup; (2) the scheduler's two **persistent pools** (`WorkerPool` in `khora-control/src/worker_pool.rs`), both built once in `ExecutionScheduler::from_registry` and joined on `Drop`: the waves' pool runs every member of a concurrent wave as a `'static` job (reaching its inputs through `Arc<LaneBus>`/`Arc<Runtime>`; a wave of one runs inline on the calling thread), and the background pool (`scheduler/background.rs`) runs `ExecutionPhase::BACKGROUND` layers and layer preparations off the frame. No agent reaches the `World`, so it never crosses a thread boundary and no `unsafe`/lifetime-transmute is needed. The pool threads are scheduler-owned and never escape its lifetime. Test code may also spawn threads for isolation. The hub runs no engine: each of its network calls (download, sign-in, releases) runs on a thread of its own. A tool's startup has no exception: the engine boots first, and the tool files its heavy work (project index, scene, script compile) with the engine's families by ticket, its loading film waiting on them through the SDK's `Readiness`.
- **A backend a concurrent wave can reach never deadlocks, by construction.** Lanes prepare and record in concurrent waves, so the device, the pipeline system, an atlas — every runtime backend or resource a lane reaches — is called from several threads at once. Its locks are **leaves** (held only to look up, insert or remove, never across a call out), or sit above leaves in one declared order that only descends (the `PipelineSystem` holds its lock across device calls; the device's single `Registry` lock is the leaf below it). Nothing calls back up while holding a lock. A new backend states its order in its trait's docs (`GraphicsDevice`, `PipelineSystem` in `khora-core`), and a concurrency test on the real implementation guards it (`khora-infra/src/graphics/wgpu/device/tests/concurrency.rs`).
- **No hand-written access or contention.** A family's `Contention` (the deck slots it writes and reads, the runtime entries it reads or locks) is derived by `LaneAgent` from its lanes' typed I/O — the `#[derive(LaneInputs)]` / `#[derive(LaneOutputs)]` declarations — never written by hand. There is no world access to declare: no agent or lane reaches the `World`. Two agents share a concurrent wave only if their contentions are disjoint; reads do not conflict with reads.
- A lane reaches the runtime only through its typed inputs; an agent's `wake` only through `EngineContext::resource` / `::locked`, which refuse what the contention did not declare. `EngineContext`'s runtime is private (xtask `engine_context_runtime_field_is_private`). Declare only the inputs a lane reads: an extra one silently serialises a wave that could have run concurrently, and no test reddens.

## Never, in a family
- Write an agent. **A domain writes a family, lanes and a registry line; `LaneAgent` is the only `Agent`.** The family is a `LaneFamily` (`khora-lanes/src/<family>/family.rs`), its lanes implement `Lane`, and its registry line is one `inventory::submit!{ RegisteredAgent(register_agent!{ … }) }` in `<family>/registration.rs`. Boot builds one `LaneAgent` per registration (`khora-agents/src/lane_agent/`); the xtask check `only_lane_agent_implements_agent` refuses any other `impl Agent` outside tests.
- Give a family more than one agent, or an agent any job other than answering GORNA, choosing its row and installing its layers. An agent has no `execute`: the scheduler runs its family's place, and wakes the agent only for an event.
- Offer one `StrategyId` twice in a family — boot refuses it, and a family's rows, pins and layers are named by it.
- Make a family of a subsystem that doesn't need GORNA negotiation — use a direct service (`AssetService`, `SerializationService`, `EcsMaintenance`).

## Skills
- [`add-a-family`](../skills/add-a-family/SKILL.md) — add a budget-negotiating subsystem.
- [`debug-frame`](../skills/debug-frame/SKILL.md) — diagnose a wrong row pick / budget behaviour (uses replay).
- [`build-and-test`](../skills/build-and-test/SKILL.md) — verify.
