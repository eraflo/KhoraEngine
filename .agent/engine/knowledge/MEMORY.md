# Knowledge — Working Memory

Living state of the engine. Update when state changes (build status, latest work, known issues).
Deep history lives in git and `docs/plans/`.

## Current state
- **Branch**: `dev`.
- **Build**: `cargo gate` green. It skips each step whose files have not changed since it passed, and runs its failed
  tests again alone (`xtask/src/gate/`; the book, *setup*, "The gate"). `cargo xtask check` checks what differs
  from the last commit (`xtask/src/check/`), then `xtask`'s own tests, which read every crate.
- **Tests**: the GPU and the pipeline system are faked once, in `khora-testkit`; scripts are compiled and run by
  `khora-script/tests/it/support/`, its unit tests by `src/tests/rig.rs`; the SDK's tests boot an `App` of
  `khora-sdk/tests/it/rig/`, the families' share `khora-agents/tests/it/families/mod.rs` and its tables. A public item only tests use is refused
  (`xtask/src/lint/unused.rs`); the ones kept say what for in `xtask/tests/layout_allow.txt`. What a script does is tested in
  `khora-lanes/tests/it/script/` (`in_play/` over a world, its session `behavior_session.rs`); `khora-agents` keeps what its agent does.
- **How an agent works here**: `SOUL.md` and `RULES.md` alone are always loaded (about 1,000 words); each domain's rules are in
  its `reference/` doc. A step follows `skills/implement-plan`. Under Claude Code a turn that changed Rust files
  `cargo xtask check` has not read is sent back once, and a summarized session is given the plan's Status and the
  checklist (`installer/lib/session.mjs`); `khora-ai.mjs measure` says what the work cost by role. `cargo mutants
  --in-diff` finds what no test watches, 8 mutants at a time (`skills/build-and-test`).
- **Benches**: `cargo xtask bench` runs each on the last commit and on the working tree, seconds apart, and says what
  moved; `--record "<subject of the commit>"` keeps both in `benchmarks/measures.jsonl` (`xtask/src/bench/`; skill *build-and-test*, "Benches").
- **The asset pipeline is closed** (G1–G6e, G8); G6f (previews) waits for the new editor, G7 (scripts as an
  asset kind) for Ergon's resumption. How to add a kind: `docs/src/how-to/add-an-asset-kind.md`.
- **Next** (owner, 2026-12-24; `docs/src/roadmap.md`, *What comes next*): the bug batch and the ECS core (one
  row per domain, markers as bits) are done. Now layered saves (a prefab is a **stamp**, its copy an **imprint**;
  game saves, imprints and simulated poses are sheets, `khora-data/src/scene/sheet/`; live imprints follow their
  edited stamp, `scene/reconcile/`; two versions of a scene merge by entity and value, `scene/merge/`, called by Git
  through `khora-editor merge`; a game saves off the frame from a photo of the world, `ecs/world/photo.rs`, `khora-io/src/game_saves/`;
  a game goes back to a checkpoint in place, `ecs/world/laid.rs`, `khora-io/src/checkpoints/`; the editor's
  Play lays one and Stop returns to it, `khora-editor/src/commands/mod.rs`; pages and
  entities know their zone, which leaves the world and comes back whole, `ecs/world/zoning/{zones,detached_zone}.rs`;
  a game opens a level as a zone, leaves it and finds it as it was, its travellers going along, `scene/zone/`, `khora-io/src/zones/`;
  every load lands by whole pages, built off the frame, `ecs/loose/`, `ecs/world/row_moves/landing.rs`;
  what names an entity of a zone left finds it again, `ecs/world/{zoning/sleepers,identities/directory}.rs`, `scene/zone/unnamed.rs`;
  a game of several levels is saved in one file, a sheet per place, `scene/save/{save_file,writing,opening}.rs`;
  a patch reaches what left its level, `scene/away/`; a game loads without a mod that is gone, what depended on it asleep, `scene/dormant/`; what a game keeps outside its world is saved with it, `scene/save/sections/`, and a save
  keeps the one it replaces, `khora-io/src/{fs/keeping_former,game_saves/on_disk}.rs`;
  a stamp is laid and read once for all its imprints, `scene/stamp/expanding.rs`; a sheet knows what it was written over, and its bodies load awake over something else, `scene/save/ground.rs`; a studio says in `saves.ron` what of old saves is
  forgotten, moved or started at a value, `scene/directives/`; the game a build staged tries old saves of `<project>/saves/`, one started per save, `khora-sdk/src/saves_tried/`; a list both sides changed is merged by its elements, `scene/sheet/parts.rs`), then a cleanup pass, stamps with knobs; Ergon; a trial game; the SDK, a UI system, a new editor.
- **Open**: #318 (the background pool lent by GORNA), #327 (a flaky SDK scripts test), #330 (changes the OS loses are never
  rescanned, and two flood tests that depend on the disk's speed), clock tests that fail on a loaded machine
  (#331, and one of `pace_in_the_loop`), #328 (the IBL bake's
  own equirect upload), #322/#323 (residency perf); a frame-time comparison of the named index on a heavy scene
  was not made. G5 closed #302, #307, #319, #320, #321, #324, #325.

## Latest work (2027-01-02) — the cleanup pass: one path instead of copies
- **A load is prepared one way** (`LoadCatalog` and a hold); stale, it adds nothing (`NotLoaded`) and the hub prepares it again.
- **Work filed by ticket** has one board (`khora-io/src/tickets.rs`); what a prepare read travels with its load (`ReadLoad`).
- **Speed**: a query finds its columns once per page (`ecs/query/cursor.rs`, `cells.rs`; `Cells`, `Seat`, `TickCell`); a new
  `World` shares the build's registrations; a record's names are shared (`RecordName`, never a `String` per field); a
  collapse reads each stamp once (`scene/stamp/compared.rs`).
- An agent is held once (`HeldAgent`), the arbiter's problem built once per round, the decision journal serialised from its real types.

## Latest work (2027-01-01) — the cleanup pass: duplicates removed
- **Gone**: the snapshot encoding of scenes (`FastestLoad`), the WAV decoder beside Symphonia's, a few duplicates.
- **Kept though nothing calls them yet** (owner): the in-house physics pieces, the 2D types and the math helpers, the
  GPU contract's entries, growth planning and the per-link transfer cost in GORNA, the metrics registry.
- The engine has one `MetricsRegistry`, in the runtime's resources; the asset decoders record in it.

## Latest work (2026-12-24) — asset pipeline closed (G8)
- **A mesh with no material is a problem listed while it lasts** (`render/mesh_without_material.rs`), through a
  check over entities (`EntityCheckRegistration`), run and reported by `component_checks`.
- **A game declares an asset kind with the SDK alone** (`khora-sdk/tests/it/kind_of_a_game.rs`, the how-to's code):
  `AssetDecoder` and `DecoderRegistration` are re-exported, and an exported macro names no crate but through
  `$crate` (`exported_macros_name_only_their_crate`, `xtask/src/lint/macros.rs`).

## Latest work (2026-12-22) — struct tidy
- **One struct instead of copies, one state instead of exclusive fields**, crate by crate, behaviour unchanged:
  the DCC (`dcc_service/shared.rs`, one `Shared` for the service and its thread), scripting (`Checked`, `SpawnPlan`),
  the agents (`LaneAgent` holds one `LaneEntry` per lane and one `Row` per row), a family's place (`Home`,
  `Preparations`).
- **The frame time aimed for comes from the display** (`d9d50a70`), no constant; heat and battery cap it at 30 and
  20 fps.
- The wgpu device's ids and VRAM counts (`device/{id_counters,vram_counters}.rs`), the pipeline system's hot-reload
  state (`pipeline_system/overlays.rs`) and each cached pipeline with its spec (`Cached`).
- **Nothing serialized of a script is read with a guessed field**: a `Program`, a `Machine`, a save's frozen forms and
  a behavior's companion are refused when one is missing. A companion refused is logged; its behavior starts afresh.
- **A pipeline's id survives a shader hot reload** (`GraphicsDevice::replace_render_pipeline` /
  `replace_compute_pipeline`): lanes keep the ids they hold. A pipeline wgpu refuses is an error
  (`PipelineError::CompilationFailed`), never handed out.
- The asset service (`DecodeQueue`, `ChangeFeed`, `Containers`), the window's and viewport's targets; the hub's one
  `ReleaseFetch` and one `EngineDownload`, shared by its screens.
- **A struct holds at most 16 fields** (`structs_hold_at_most_16_fields`, `xtask/src/lint/structs.rs`); the 11 that
  hold more are listed with their reason. The Rust editor is not tidied: it will be written anew in the engine's own
  UI system, once the short-term roadmap is done.

## Latest work (2026-12-20) — asset liveness (G5)
- **One rule for every copy**: a copy lives while something names it (component, resource, script field, a value
  they name, a pin); one nothing names sleeps (`LivenessConfig`, 2 runs and 30 s) and goes oldest first, whoever
  holds it: device copies (`Holder::Copies`), stored values (`Holder::Store`), the service's served/current sets
  (`forget_freed`). The data layer reads no budget (owner, 2026-12-14).
- **Shedding**: a stored value no `CpuReaderRegistration` wants, read from a file or a local source at its present
  generation (`Rereadable`), drops its bytes once its device copies are made; asked back through `Restores`.
- **What is named** is kept by page (`SharedNamedIndex`, refreshed on read; `NamedSet::scan` is the oracle).
- **Pins**: `GameWorld::pin(scope, &asset_ref)` / `unpin(scope)` (`AssetPins`).

## Latest work (2026-12-13) — every device copy is a residency
- **The runner** (`khora-data/src/residency/runner/`): one per registered residency (`register_residency!`),
  `wanted = Named | NamedBy(&[kinds]) | Dependency`; makes copies off the frame (`off_frame/`), keeps a replaced
  copy until its dependents are remade, chains dependents in their dependency's pass, retires and releases at
  maintenance. Its ledger holds five parts (`ledger/`: lineage, releases, off_frame, refusals, next_run).
- **Five residencies**: meshes, textures (one copy per `TextureForm`, mip chain drawn on the GPU), materials,
  UI images (atlas with pages, copies carried by a GPU copy when the atlas is rebuilt), fonts (`font_on_text`:
  registered on the glyph rasteriser and the shaper, unregistered only while they hold that very file).
- `Residency::make` / `derive` receive the asset's uuid. Contract: `docs/src/concepts/residency.md`.

## Latest work (2026-11-17) — Phase 7 done, conventions enforced, docs site
- **The contract as the code holds it.** A domain writes a family, lanes and a registry line; `LaneAgent`
  is the only `Agent`. Layout: `khora-core/src/lane/{contract,plumbing}/`; `RegisteredAgent` +
  `registered_agents()` in `khora_core::agent::registration`; one folder per family in
  `khora-lanes/src/<family>/` (`family.rs`, lanes, `registration.rs`; `overlay/{grid,wireframe,gizmo}/`);
  `khora-agents/src/` = `lane_agent/` + `registered_agent.rs`; residencies in `khora-data/src/residency/`;
  family tests in `khora-lanes/tests/it/<family>/` and `khora-agents/tests/it/families/<family>/`. Each
  rule is an xtask check (`xtask/tests/layout.rs`, `crate_graph.rs`).
- **Phase 7** (7a dead code `e19a4739` → 7h `9e0a56a0`): shims and dead items removed; the layout above;
  one primary type per file, in-file order, functions under 200 lines, large files split; public type
  names declared once (`CostBasis`, `LaneRun`, `PreparedLayer`, `StagedComponent`, `TrustLayer`, …);
  comments to the style guide (`conventions.md` §9b) crate by crate, what they lost moved to the book;
  shared helpers (`khora_io::fs`, `khora_core::sync::{LockExt, RwLockExt}`), atomic saves, the typed
  `EditorRequest` queue, `AssetType` with one extension table, measured per-frame costs.
- **Follow-ups after Phase 7** (`cc31b38d`): a packed game compiles its scripts from its pack
  (`ModuleSource`, `PackModules`); every start checks the pack's seal (`GameSeal::enforce` in
  `EngineBootstrap::begin_with`); a learnt correction says whether it was measured (`Correction.runs`);
  a row priced at no time is lent the frame's target; a file made at a renamed asset's old path gets a
  derived UUID of its own; File > Open Project is wired.
- **Conventions enforced by tools** (`0bcbcfcf`, plan `docs/plans/conventions-enforced.md`): workspace
  lints (`missing_docs`, clippy doc lints, `unwrap_used`, `print_*`, `undocumented_unsafe_blocks`),
  `clippy.toml` disallows `std::thread::spawn` and glam types, a `cargo doc -D warnings` step in the gate;
  `cargo xtask lint-file` runs the file-local checks, from a `PostToolUse` hook and the pre-commit hook;
  "Before you write" in `conventions.md`; every violation fixed in one pass.
- **8a** (`9b7834a2`): the book as an Astro Starlight site in `docs/site/` reading `docs/src`, rustdoc under
  `/api`, xtask `docs_site_nav_is_the_summary`. **8b** (`e430f94d`): the landing page as the site's index;
  its frames as a release asset (`npm run frames`). Detail: `reference/documentation.md`.

## Open
- The owner's to-do from 8b/8f: create the `landing-frames-v1` release (until then the site builds with
  its posters); set the repository's Pages source to "GitHub Actions" before the first deploy from `main`.
- `hidden_entities` is never filled: per-component activation is an ECS feature still to design (every
  Flow must honour the flag, or it is decorative).
- macOS: stamping a pack key breaks a binary's ad-hoc signature (re-sign after stamping).

## Earlier milestones (condensed; see git and `docs/plans/`)
- **2026-11 — agents/lanes contract, phases 1–6**: typed lanes and families, `LaneAgent`, GORNA as a
  protocol (envelopes, epochs, replay), lanes as layers, the arbiter (proposers behind a shield), the
  trust boundary (`khora-io/src/trust/`, signed packs). Decisions 22–25 in [`decisions.md`](./decisions.md).
- **2026-11-03 — frame governor**: `FrameReport` + governor replaced the PID; VRAM budget; DCC reads hardware.
- **2026-10-30 — CRPECS change detection**: world clock, column ticks, `Changed<T>`, `Mut<T>`; docs
  `docs/src/concepts/change-detection{,-formal}.md`.
- **2026-10-25 — unusable component values**: `#[component(check = …)]`, `try_*` math constructors, one
  list of shining lights (`render::shining_lights`).
- **2026-10-04 — persistence redesign**: records by name, `PersistentId`, atomic loads, game saves as
  three-way merges, stamp links, Ergon resume tiers. Detail: `reference/ecs-data.md`, `reference/scripting.md`.
- **2026-07 — editor**: dock (`DockTree`), scrolling, keyboard API, deterministic scene tree, modal
  confirmations, `ComponentProvenance`; stable asset identity (`.khora/asset-registry.ron`, decision 12).

## Architecture decisions
See [`decisions.md`](./decisions.md). 17 workspace members (14 `khora-*`, `sandbox`, `xtask`,
`workspace-hack`), plus `khora-macros` as a non-member path crate.
