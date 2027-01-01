# Khora Engine — Rules

What holds everywhere. What a tool checks is not written here: its message says what to do. Each domain's own
rules are in the doc [`SOUL.md`](./SOUL.md) names for its crates: **read that doc before changing them**.

## 1 — Code
- Before writing, read [`conventions.md`](./conventions.md), *Before you write*.
- Errors are returned, never `unwrap()`ed: a panic in render code ends the frame loop. Validate at the boundaries
  (user input, files, GPU results); trust internal callers.
- No `Box<dyn Any>` in place of a trait. No mutable global state: a lane's `#[deck]` output, a runtime resource or a component.
- Math is `khora_core::math`; logs are `log::*`.
- A test pins a behaviour, never that an item exists, and uses the doubles of `khora-testkit`.

## 2 — Verify
- `cargo t -p <crate> [filter]` while iterating, `cargo xtask check` before any report, `cargo gate` once before a
  commit. Detail: [`build-and-test`](./skills/build-and-test/SKILL.md).
- A test the gate lists as **unstable** is named in the report.
- **Never accept a reference image yourself**: `cargo xtask accept-render` runs only on the owner's yes, once they saw the
  pictures. A refactoring changes no picture.

### 2b — Build cost
Every optional feature, extra feature set or test binary builds or links the engine again. Before adding a
dependency, a feature, a crate or a test binary: [`reference/build.md`](./reference/build.md).

## 3 — Architecture
- Dependencies point down (`Control → Agent → Lane → Data`), never in a cycle. Tiers and the brick for each kind of
  work (Flow, DataSystem, Residency, Backend, Service, Lane, Family…): [`architecture.md`](./architecture.md) §2, §2b.
- A new piece is registered as its brick says, never wired by hand in engine code.
- **Adapt the HOW, never the WHAT**: automatic adaptation changes representation (strategy, quality, memory layout),
  never what a game can observe.
- Lanes read Views from the `LaneBus` and write typed outputs; they never see the `World`. Flows only read it. What writes
  it is a `DataSystem`.
- The DCC decides how much, the agent decides how. `LaneAgent` is the only agent: a domain writes a family, its lanes and a
  registry line. Hot-path work is always a lane.
- Traits live in `khora-core`, backends in `khora-infra`. A `khora-core` trait changes with all its implementations. GPU
  objects are typed ids (`TextureId`…), never wgpu handles.

## 5 — Concurrency
- Never `std::thread::spawn`: concurrency goes through the DCC. Locks a wave can reach are leaves, or sit in one
  declared order. Detail and exceptions: [`reference/control-gorna.md`](./reference/control-gorna.md), *Concurrency*.

## 6 — Subsystem boundaries
- Rapier, CPAL, Taffy and wgpu are called inside `khora-infra` only.
- Shaders are `.wgsl` files composed by the `PipelineSystem`, named by lanes, never strings in Rust.
- Every project file is read through the trust boundary (`khora-io/src/trust/`).
- A scene holds what was authored; a save holds how play differs from it. Never save page memory, never write a payload
  migration. Detail: [`reference/persistence.md`](./reference/persistence.md).

## 7 — Components
- Derived with `#[derive(Component)]`, given a provenance, watched through `Changed<T>`, never polled. Detail:
  [`reference/ecs-data.md`](./reference/ecs-data.md), *Components*.

### 7b — Ergon
- The script language's rules: [`reference/scripting.md`](./reference/scripting.md).

## 9 — Do not touch
- Generated wrappers (`CLAUDE.md`, `AGENTS.md`, `GEMINI.md`, `.claude/`, `.cursor/`, `.gemini/`,
  `.github/copilot-instructions.md`): edit `.agent/engine/`, they are written again from it.
- `target/`, vendored code, files outside this repository; `Cargo.lock` but for a wanted dependency change.

## 10 — Permissions
- **Stop after every step (invariable).** A step of a plan ends with a report and a wait for the owner's check. A
  "continue" covers the step it answers.
- A design is coded only on the owner's explicit yes.
- **Free:** reading, `cargo` checks, tests and runs. **Ask first:** a dependency or tool to install, any git write, deleting files
  or branches, a release build. **Never without their word:** a push, a pull request, `.github/workflows/`.
- Never commit a secret nor a personal path ([`security-privacy.md`](./security-privacy.md)).
