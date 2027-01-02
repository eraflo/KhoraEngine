# ECS / Data — reference

Domain knowledge for Khora's data layer. Read before changing its crates. Scenes, saves and stamps: [`persistence.md`](./persistence.md); assets and
their copies: [`assets.md`](./assets.md).

## Scope
CRPECS internals, component storage and queries, the AGDF layout learner, component registration, the
read-only Flow / DataSystem machinery.

## Key files
- ECS: `crates/khora-data/src/ecs/` (`world/`, `storage.rs`, `soa.rs`, `query/`, `query_plan.rs`, `bitset.rs`).
- AGDF layout: `crates/khora-data/src/ecs/layout/` (`LayoutAdvisor` in `mod.rs`, `Ucb1` in `bandit.rs`, `DecayCounter` in `decay.rs`).
- Components: `crates/khora-data/src/ecs/components/` (self-registered through `inventory`).
- Provenance: `ComponentProvenance` in `crates/khora-data/src/ecs/component_types/component_registry.rs`.
- Registration: `ComponentRegistration` (`provenance`, `formerly`, `resumable`, `merge`, `column_to_record`, `stage`,
  `traced` — its mirror's schema trace, once: `Traced { summary: TraceSummary, names_assets, asset_paths }` —,
  inspector `to_json`/`from_json`) in
  `crates/khora-data/src/scene/component_registration/mod.rs`.
- Flows / DataSystems: `crates/khora-data/src/flow/`, `crates/khora-data/src/ecs/systems/`.
- Derive macro: `crates/khora-macros/src/component/` (`mod.rs` the derive, one file per part it builds;
  `saved_view.rs` the component's `Serialize` through a borrowed view of its saved fields and
  `Deserialize` through its mirror; `references.rs` its `AssetReferenceRegistration`).

## Hard rules
- `#[derive(Component)]` for every component (auto `SerializableX` + `From` + `inventory` registration).
  Attributes and their effect: [`../conventions.md`](../conventions.md) §4. `no_serializable` removes the
  registration (never saved/inspected) — it is not "runtime state"; use a provenance.
- **AGDF adapts representation only** (SoA↔AoSoA), self-bounded by a cost/benefit test, observed by the DCC
  via telemetry — it never changes which components an entity has.
- **Flows are read-only projectors** (`select → project`); they never mutate the World. World mutation goes
  through `DataSystem` invariants registered via `inventory` — never wired by hand.
- **An asset's copy on a device is a residency**: a DataSystem at `PreExtract`, after the asset reload and
  the resolver, that makes, keeps (per source copy) and releases it. A lane reads the store, never uploads.
- The `Ucb1` bandit is deterministic (no RNG) for reproducibility.
- **Queries:** `World::query(&self)` requires `ReadOnlyWorldQuery` (an `unsafe` marker; a new query term that
  only reads must implement it, one that writes must not). Writing goes through `query_mut`, which panics on a
  query naming one component twice (`WorldQuery::accessed_type_ids`, undeduplicated). What a term needs of a page
  is found **once per page** (`WorldQuery::columns` and `filter`, kept by `query/cursor.rs`), never per row:
  `fetch` and `row_passes` look nothing up. A joined term keeps the page it last read (`query/seat.rs`). Every filter judges
  (`row_passes`, or `admits` in a join) before any term reaches its value.
- **Query pointers** (Miri, Stacked Borrows): one kept for a page is the buffer's own (`as_ptr`, `as_mut_ptr`:
  `query/cells.rs`), never derived from a slice, a `&mut ComponentPage` or a reference into a map: a reborrow would end
  the items already handed out. Guards note their writes through a `TickCell` (`columns/tick_cell.rs`), which several may
  share. A column shared with a photo is copied at the first row the filters keep, never on entering the page.
- **Spawning:** `spawn` panics on an unregistered component type or a bundle naming one twice; `try_spawn`
  returns `SpawnError`. Queries keep no plan: `World::query_walk` picks the driver domain at each run (fewest matching rows, then domain index).
- **Keys, not World-local ids.** Page columns are keyed by `ComponentKey` (`Rust(TypeId)` | `Declared(u128)`,
  `ComponentKey::named` = FNV-1a 128 of the name) in a `ColumnMap` (`KeyHasher`, no second hash). A page must
  stay readable without its `World` and a component keep one key across worlds — never key storage by an id a
  registry assigns. One `ComponentVTable` per component (`component_registry.rs`): key, short name, domain,
  layout, provenance, `columns: Arc<dyn ColumnOps>` (`RustColumns<T>` zero-sized; `PackedColumns` for a
  declared component). Short names are unique across Rust and declared components.
- **Typed field access, no JSON on the per-frame path.** `khora_core::script::ScriptField` (`field/mod.rs`) is the
  one answer to "what is this Rust type to a script" (`ergon()`, `to_script`, `from_script`; `f32` refuses
  non-finite values, narrow ints are range-checked; `u64`/`usize`/`f64` deliberately not implemented). The
  derive emits `Component::{script_fields, script_type, read_field, write_field}` from `included_fields` (skip
  honoured) through autoref specialisation (`field::probe`) — a field of another type is "not accessible", not
  a compile error. `ColumnOps::{field_slot, field_type, read_field, write_fields (all or nothing), snapshot}`
  → `ColumnSnapshot` (a typed copy, converted only when a row is read). The script-command applier writes by
  slot through them (`row_mut().write_fields`); attachment is decided by `World::row`, never by a clone.
  The mirror spells fields with `ComponentRegistration::script_type`, never by parsing type names. JSON stays
  for the editor, scene files and the hierarchy (`Parent`/`Children`).
- **Declared components** (`World::register_runtime_component`, `relayout`, `add_runtime_component`,
  `row`/`row_mut`, `remove_component_by_key`; `ecs/packed/`, `ecs/world/runtime.rs`) live in their domain's
  pages and migrate by key (`ecs/world/row_moves/migration.rs`); `move_component_domain` moves every row to another
  domain, `relayout` keeps a value by name where its kind is unchanged or an int widens to a float exactly. A
  record holding one describes it (`SceneRecord.declared`, `scene/declared.rs`): scenes, stamps, game saves,
  compact v3 (v2 when none). Cells are **self-typed** (each field a serde-tagged `ScriptValue`), so the table
  only registers a missing component; a cell is mapped by name and by value. A capture compares under the
  world's declaration (`save::as_read(.., under)`); laying a sheet keeps the cells as the files hold them
  (`save::as_held`, `scene/declared_cells.rs`), so records of several script versions meet with no loss and
  the world arbitrates at the load. A level that still declares the component as when the sheet was taken
  (`Sheet::redeclared`, a digest) is read as the sheet declares it (`conform`); one saved again since is right
  about its fields (`sheet/script_columns.rs`). `described` joins two declarations (`with_fields_of`).
- **Change detection** (`ecs/columns/tick.rs`, `world/clock.rs`, `mut_guard.rs`, `query/changed.rs`; docs
  `docs/src/concepts/change-detection{,-formal}.md`). The world clock `t` (one tick per DataSystem run and Flow
  run; `begin_run`/`end_run`; agents never write the world, so they open no run), each page column's `ColumnTicks { summary σ, floor φ, rows τ }`
  (row ticks only for **observed** keys, only while they move), the page order version ω. Invariants: **I0**
  `s_o < t`, **I1** `last ≤ σ`, **I2** `last ≤ max(τ, φ)`, `φ ≤ σ` — every write path and every move must
  keep them (property tests `no_change_missed.rs`, `write_invariants.rs`).
  - Every write stamps: through `Mut<T>` (what `query_mut` / `get_mut` / `get_many_mut` hand out; first
    `DerefMut` stamps; `set_if_neq`, `bypass_change_detection`, `into_inner`), or by value (`set_component`,
    `write_column`, `RowMut`, `relayout`, `for_each_soa_column_mut` → `World::stamp_row` / `stamp_column`). A
    new write route that skips the stamp is a missed change. A system recomputing a value every frame writes
    it with `set_if_neq`.
  - A move is not a change: migrations, swap-removes and compaction carry `max(τ, φ)` and move ω.
  - Readers: `Changed<T>` (`.since(tick)`, default 0 = everything), a DataSystem's `SystemContext { since }`.
    Page/row filters (`WorldQuery::page_passes` / `filter` / `row_passes`) are asked of Native iterations only; Transversal
    judges through live locations.
  - `ecs_maintenance` frees quiet row arrays (`free_quiet_row_ticks(QUIET_ROW_TICKS)`): `φ := σ`.
  - `domain_epoch(d)`: the tick of the domain's last write or row move, raised by the stamps, the guards, and
    `note_page_changed` (the page's one domain, wherever a row is pushed or ω moves) — never by handing out
    access. Ticks are never saved.
- **Orphans.** Leaving a row behind goes through `World::orphan_row` only: it sets the page's `has_orphans`, which is what
  makes a query check liveness row by row. A page without it holds only live rows; a route that leaves a dead row
  without it yields ghosts.
- **One row per domain.** A page has one domain (`ComponentPage.domain`), an entity one row in each domain it has
  components in, none when it has none. Every new row goes through `World::place_row` (spawn, `spawn_at`, a load) or a
  migration, and pages through `StorageManager::find_or_create_page(domain, signature, zone)`. "Is this row real" has one
  answer, `World::is_live_row`.
- **A zone's rows are three sorts of page** (`PageGroup`: `Game`, `Shared`, `Own(zone)`), chosen by how many rows of the
  signature the zone has (`storage.rs::ZONE_ROWS`). The truth of whose an entity is lives in `EntityMetadata.zone` alone;
  `ComponentPage.zones` counts live rows per zone, so a route that adds a live row calls `StorageManager::gain_row` (or
  `World::point_at`) and one that ends one calls `lose_row` (or `World::part_from_row`). Rows are regrouped by
  `World::regroup_zones` in maintenance only, never by a query or a spawn, and keep their ticks. A row is copied to
  another page through `world/row_moves/row_copy.rs::RowWriter` only. Never find a zone's entities by page alone: one with no
  component has no row.
- **A zone taken out** (`World::take_zone_out` → `DetachedZone`) holds its ids back in `EntityStore.out` under a number no
  other taking out has: put back in, woken by an opening, forgotten, or asleep until a search gives them back. It goes back only into the world it left,
  as long as no component was declared since; a sheet wiped below it makes it stale. Read it with `to_world()`.
- **A marker is a bit, not a column.** A component of size 0 (Rust) or without fields (declared) — `ComponentVTable.marker` —
  is never in a page's `keys`: `ComponentPage.markers` keeps one bit per row (`ecs/columns/marker_column.rs`), its ticks in `ticks`
  under its key. Putting it on or taking it off leaves ω, the rows and `has_orphans` alone, and raises the domain epoch.
  Ask presence and values through the page's accessors only (`holds`, `cell`, `cell_mut`), never `columns.get` or `keys`:
  those miss every marker. A query term over a component overrides `row_passes` with `query/mod.rs::row_has`.
- **A column holds one value per entity.** `Component` and `ComponentBundle` are safe traits, so the engine never trusts
  their hooks: a new row is pushed under a guard (`NewRows`, a migration's `NewRow`) that takes it back on a panic,
  `ComponentRegistry::check_new_row` refuses a hook that wrote anything but one value, a removal finishes in every
  column even when a `Drop` panics, and a query checks the row against the column. `AnyVec` is sealed.
- Verify `unsafe` query/storage changes under Miri: `cargo +nightly miri test -p khora-data --lib -- <filter>`.

## Components
- `#[derive(Component)]` for all ECS components; the macro generates the `SerializableX` mirror + `From` conversions and self-registers a `ComponentRegistration` via `inventory`.
- `#[component(skip)]` for non-serialized fields (GPU handles, runtime caches).
- Every saved value's form (a component, a material, a local source) never holds a serde shape read by `deserialize_any`, at any depth: no internally tagged enum (`#[serde(tag)]`), untagged enum, `#[serde(flatten)]` or struct variant of an adjacently tagged enum (use an externally or adjacently tagged enum, and fields of its own). Serde's buffering drops what a save tells its reader. The schema trace sees them. More widely, **every saved value must trace complete**, or the SDK boot refuses it by name (`check_component_shapes`, `check_material_shapes`, `check_local_source_shapes`): the assets and entities a value names are known from its trace, and a field whose type refuses every placeholder stops the trace before any shape past it is seen, so let each type read every value of its shape and leave refusing values to a `check`. Detail: [`persistence.md`](./persistence.md), *Shapes a saved value cannot hold*.
- Every `#[component(...)]` key is checked at compile time (`khora-macros/src/component/keys.rs`): the type takes `domain`, `provenance`, `check`, `layout` (`"soa"` or `"aos"`), `formerly`, `resumable`, `no_serializable`; a field takes `skip`, `formerly`, `merge` (`"keep"`, `"relative"`, `"highest"`), `tolerance` (a float), `whole`; a `Vec` field with neither `merge` nor `whole` merges by its elements. An unknown key, a key at the wrong level, a key given twice, a flag with a value or a value of the wrong kind fails the build on that key. So does a key `no_serializable` leaves dead, since it registers nothing: `check`, `provenance`, `resumable`, `formerly` (type or field), `merge`, `tolerance`, `whole`. The lane derives' `validate` and `#[ergon_fn(name, cost)]` are checked the same way. A new key goes in the key list and its reader together.
- **A component that must be watched is declared by its observer, never polled.** A `DataSystem` or `Flow` that reacts to changes lists the components in its registration's `observes` and reads `Changed<T>` since its last run (`SystemContext::since`); it never diffs values frame to frame. Writes go through the `Mut<T>` guard or the by-value paths, which stamp the rows they wrote — a write route that bypasses them is a missed change. A value recomputed every frame is written with `set_if_neq`. Detail: §Change detection.
- What an *entity* lacks, that no single value shows (a mesh with no material), is an `EntityCheckRegistration` (`khora-data/src/ecs/component_types/entity_check_registration.rs`): a `fn(&World) -> Vec<EntityProblem>` run by the same `component_checks` DataSystem and reported the same way. Its query matches the entities at fault alone.
- `#[component(no_serializable)]` **removes the `ComponentRegistration`** (`khora-macros/src/component/mod.rs:72-78`): the component is never saved, never inspected, never reachable by name. It is not "runtime state" — use a provenance for that. No shipped component uses it today.
- Choose a **provenance** (`ComponentProvenance`, `khora-data/src/ecs/component_types/component_registry.rs`): `Authored` (default) and `ToolAuthored` are saved in scenes; `Derived` and `Runtime` never are. Add `#[component(resumable)]` to `Runtime` state a **game save** must keep so play resumes, or `resumable = path`, a `fn(&World, EntityId) -> bool`, when most entities have nothing to resume (`SimulatedTransform::is_moved`) (`PlaybackState`, where a source is in its sound; a behavior's state companion `Guard#state` is registered resumable at run time).
- Declare a component's domain with `#[component(domain = Physics)]`. Only hand-written impls stay explicit in `World::new`.
- A component that can hold values the engine cannot use (a camera's near plane at 0, a light's range of 0) declares `#[component(check = Type::check)]`, a `fn(&Self) -> Vec<FieldProblem>` naming each field by its dotted JSON path. A check **never rewrites nor refuses** a value: a load reports `ReportKind::Unusable` (the value is kept), the running world reports to `khora_core::problems::Problems` as `ProblemSource::Data` (the `component_checks` DataSystem), the inspector shows the message under the field. Whatever is built from such data uses the math's `try_*` constructors (`Mat4::try_perspective_rh_zo`, …), never the asserting ones: bad data renders nothing and says why, it never panics the frame.

## Skills
- [`add-a-component`](../skills/add-a-component/SKILL.md) — define + register a component.
- [`debug-frame`](../skills/debug-frame/SKILL.md) — investigate a missing/stale `View` or layout thrash.
- [`build-and-test`](../skills/build-and-test/SKILL.md) — verify (round-trip tests in `khora-data/tests/scene_records/`).
