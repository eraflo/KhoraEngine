# Editor UI/UX — reference

Domain knowledge for the Khora editor UI. Consulted during Research (dispatch the `codebase-*` subagents
to apply it to concrete files). For any design decision, use `/impeccable`.

## Scope
khora-editor panels (inspector, asset browser, scene tree, control-plane telemetry, command palette),
transform gizmos, dock layout, theme, and the egui/Taffy plumbing.

## Key files
- Editor: `crates/khora-editor/src/` — `app/` (`EditorApp`, play-mode → engine-mode), `panels/`
  (`workbench.rs` dock host, `scene_tree/`, `asset_browser/`, `viewport/`, `control_plane/`, console,
  command palette), `chrome/` (title bar, spine, status bar — all branding), `widgets/` (editor-only
  widgets; `widgets/inspector/` = cards, tabs, field `walker.rs`, `imprint_band.rs`, add-component),
  `ops/` (pure ECS ops: hierarchy, inspect, spawn, scene tree, `stamp_overrides/`), `commands/` (take the
  `EditorRequest`s queued on `EditorState::requests`: menu, scene, stamp, material, asset file ops), `scene_io/` (project-relative save/
  load, link stamps), `gizmo/`, `project_vfs/`, `hot_reload.rs`.
- Editor UI types: `crates/khora-core/src/ui/editor/` (gizmos, viewport, panels, theme).
- UI lanes / layout: `crates/khora-lanes/src/ui/`, `crates/khora-infra/src/ui/{taffy,egui}/`.
- SDK surface: `khora_sdk::editor_ui` / `tool_ui` re-exports (panels import from the SDK only).

## Stamp overrides (inspector)
- Types (`khora-core/src/ui/editor/state.rs`): `InspectedEntity::stamp: Option<InspectedImprint>`
  (`root`, `stamp`, `stamp_path`, `is_root`, `components: Vec<ComponentOverride>`, `removed`,
  `stamp_json`, `stamp_declared`, `override_count()`), `ComponentOverride { type_name, added, fields }`,
  `StampApplyScope::{Field, Component, Imprint}` queued as `EditorRequest::ApplyToStamp`
  on `EditorState::requests`, the one typed queue every panel asks the app through.
- Detect / revert: `ops/stamp_overrides/mod.rs` (`json_overrides`, `reverted`, `revert_imprint`).
  Apply: `commands/stamp.rs` → `khora_data::scene::apply_to_stamp`, which writes the file alone: the engine's
  `imprint_follow` brings the imprints on. The project's stamps are read through `ProjectVfs::stamps()`. Imprint-wide revert:
  `revert_to_stamp` in `app/mod.rs`.
- UI: `widgets/inspector/imprint_band.rs` (one line under the header: stamp link + "Apply all" /
  "Revert all"), `card.rs` (component Apply/Revert, `Icon::ApplyToStamp` / `Icon::Revert`), `walker.rs`
  + `tabs.rs` (per-field Revert, "Revert to stamp" menu).
- **Never overrides:** the imprint root's `Transform.translation` / `rotation` (they place the imprint)
  and the links themselves, `Imprint` and `Member` (also the root's `Parent`) — excluded in both the editor
  (`PLACEMENT`, `LINKS`) and `stamp/overrides.rs`.

## Asset kinds in the editor
- A kind's look is the kind's own: `icon` and `plural` keys of `register_asset_kind!`, read by
  `AssetKind::icon()` (a box when none) and `AssetKind::plural()`. The editor keeps no table of kinds:
  the asset browser's sidebar and Filter menu are `kind_rows` (`panels/asset_browser/kind_row.rs`, the
  kinds the project holds), the tile shows `kind.icon()` and its file's extension (`tile_glyph`), the
  Inspector's asset slot `kind.icon()`. Every tile has one tone (`widgets/tile.rs::tile_tone`): gold is
  the selection's.
- What an asset does is declared by its kind: `AssetKindEditor { kind, open, place, assign }`
  (`asset_kinds/`, built-ins in `builtin.rs`); `editor_for(kind)` gives a kind with none the
  defaults (open externally; place and assign through its reference component, `component_of`,
  when it has one). The viewport and the hierarchy push `EditorRequest::PlaceAsset` /
  `AssignAsset` by uuid; `commands::place_queued_assets` / `assign_queued_assets` read the kind
  from the index and run the verb. Never a `match` on kinds in a panel.

## Scripts (Ergon) in the editor
- Mount: `project_scripts/` (`follow_open_project`, each frame) — `khora_sdk::scripts::mount`/`unmount` of
  `<project>/assets`. Problems tab: `panels/problems/` (`view.rs` = pure view model: `grouped`, `tab_title`,
  re-exports `tile_badge`); `.erg` tile badge in `widgets/tile.rs` + `widgets/tile_badge.rs`; reads `khora_core::problems::Problems` (`generation()` to skip
  unchanged frames).
- Declared components (no Rust type, no JSON): `ops/declared.rs` — `declared_cards` (from
  `ComponentKey::Declared` vtables + `World::declared_row`; `#state` only while playing; state and system
  cards read-only; `orphaned = declared_by.is_none()`), `apply_declared_edit`
  (`PropertyEdit::{SetDeclaredField, AddDeclared, RemoveDeclared}` → `PackedLayout::admit` +
  `row_mut().write_fields` / `add_runtime_component` / `remove_component_by_key`), `addable_declared`,
  stamp rows (`paired_rows`, `conformed` — the stamp's row read under the world's current declaration —
  `field_overrides`, `rebound_fields`), `system_of` (the hierarchy names a system's entity `system:Name`).
  Types in `khora-core/src/ui/editor/declared.rs` (`DeclaredCard`, `DeclaredFieldView`) and
  `addable_component.rs` (`AddableComponent`, `ComponentOrigin`); `InspectedEntity::declared`, `InspectedImprint::stamp_declared`,
  `EditorState::addable_components` (filled by `extract_inspected`; the add menu never queries the world).
- UI: `widgets/inspector/declared/` (`mod.rs` cards + provenance line + header actions; `fields.rs` widgets by
  `ErgonType` — Duration in s, Angle in deg (stored rad), `T?` Set / *Set to none*, arrays, structs, entity
  drop slot). `card.rs::render_card` returns a `CardAction` (Remove/Revert/Apply); the caller turns it into
  the JSON or declared edit.
- Asset slots: one core, `declared/asset_slot.rs::render_slot` (`Held` → `Option<SlotEdit>`, drawn with a
  `SlotContext`), behind two adapters: the script field (`render_asset`, a `ScriptValue`) and a Rust
  component's JSON (`walker.rs::render_asset_slot`). The walker finds references by the registration's
  `asset_paths` (`inspector/asset_slots.rs::AssetSlots`: an `Option` has no JSON level, an item matches by
  index); never special-case a component's reference field by name.

## Hard rules
- **For every design/UI-UX decision — typography, color, spacing, layout, motion, UX writing — use
  `/impeccable`** (audit/critique/polish). Treat the docs visual language (`docs/src/design/`) as the
  reference and run impeccable's anti-pattern detector before shipping UI.
- The editor is a **pure data producer**: it sets the overlay Views (`GizmoView`, `GridView`,
  `WireframeView`) in the runtime's `Arc<HostViews>`; the scheduler publishes them on every frame's bus
  and the `grid`, `wireframe` and `gizmo` families (`GridLane`, `WireframeLane`, `GizmoLane`, each run by
  the one `LaneAgent`) render them. The backend owns no pipeline.
- UI layout through the `LayoutSystem` trait — never call Taffy outside `khora-infra`.
- Reach egui only through `khora_sdk::tool_ui` / `editor_ui` — never depend on `egui`/`eframe` directly.
- The engine has no mode; Play/Stop are the editor's. `start_editing` (in `setup`) switches SCRIPT, PHYSICS
  and AUDIO off; `process_transport` (`commands/transport.rs`, in `before_frame`) switches them on at Play
  and off at Stop, Pause only sets the time scale to 0. Never run gameplay while editing.
- Play lays a checkpoint (`GameWorld::lay_checkpoint`); Stop goes back to it and forgets it (`stop_play`, then `finish_stop`),
  at the boundary of its own frame: every `EntityId` survives. A scene opened while playing stops the play first; a new scene
  or a project let go forgets the checkpoint (`forget_checkpoints`). A save while playing
  writes Play's checkpoint, against the stamps it holds (`edited_scene`). Scenes on disk are `EditorInterchange` (compact).
- What the viewport draws over the scene is noted in `EditorState::viewport_covers` (`ViewportPanel::cover`): a press there is not
  the scene's (`viewport_takes`). A new button or card over the viewport calls `cover`.

## Skills
- **`/impeccable`** — the primary design tool. Always run it for UI/UX work:
  - `/impeccable audit <area>` — quality checks before/after a panel change.
  - `/impeccable critique <area>` — UX design review of a panel/gizmo/dock.
  - `/impeccable polish <area>` — shipping-readiness pass.
- [`run-the-engine`](../skills/run-the-engine/SKILL.md) — `cargo run -p khora-editor` to see the change.
- [`build-and-test`](../skills/build-and-test/SKILL.md) — verify the build.

Verify with `cargo run -p khora-editor`, then `/impeccable audit` the result.
