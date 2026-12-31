# API / UX (SDK surface) — reference

Domain knowledge for the public `khora-sdk` surface. Consulted during Research (dispatch the `codebase-*`
subagents to apply it to concrete files).

## Scope
The `khora-sdk` surface that game developers touch: `EngineApp`, `GameWorld` (incl. game saves),
`Vessel`, `run_winit`/`run_default`, the `prelude`, and the re-export discipline that keeps internals
private.

## Key files
- SDK: `crates/khora-sdk/src/` (`lib.rs`, `engine/`, `game_world/`, `vessel.rs`, `traits.rs`, `window_provider.rs`, `run_default/`, `scripts.rs`).
- A shipped game's assets: `game_assets.rs` (`open_game_assets`) and `game_seal.rs` — every start checks
  the pack's seal before anything (`EngineBootstrap::begin_with`); a stamped binary refuses loose assets.
- I/O surface: `khora-io` (asset/serialization).

## Persistence surface
- `GameWorld` (`game_world/`): `save_game(level, &base, goal) -> SceneFile`,
  `load_game(&save, level, &base) -> LoadReport` (atomic: on error, another level's save included, the world is unchanged), and
  `set_stamps(Arc<dyn StampSource + Send + Sync>)` — the bootstrap already sets `AssetStamps` when an
  `AssetService` is present (`engine/bootstrap.rs`). A save is taken against the game's level (`None` when all of it is in zones), and
  holds every zone, open or left; a load puts them back.
- Without a mod: a load that lacks stamps or levels fails with all of them (`SerializationServiceError::missing()`);
  `load_game_without(…, missing)`, `file_load_game_without(…, missing)`, and `go_without(missing)` for the zones opened later. What
  depended on them is `Dormant` (`khora_data::ecs::Dormant`), whole again at a load with the mod.
- While frames run: `file_save_game(GameSave { path, level: Option<GameLevel { id, file }>, goal }) -> SaveTicket`, `take_save_outcome(ticket)`
  (`SaveEnd::Written(left_out)` | `Replaced`, or `NotWritten`: the former file stands). The hub is
  `khora-io/src/game_saves/`; `EngineCore::shutdown` writes what still waits, after the app's `on_shutdown`.
- A save's file (`khora-io/src/game_saves/on_disk.rs`): `write_save(path, &save)` keeps the one it replaces as `<name>.previous`
  (`fs::write_keeping_former`; `<name>` is whole at every instant), `read_save(path)` checks every part and on failure
  (`NotRead { path, why, former }`) names the former save when that one reads. `register_save_section!` and
  `reset_sections()` for what no entity holds; the app's own, inserted in `provide`, is adopted after it.
- Checkpoints (`game_world/checkpoints.rs`, hub `khora-io/src/checkpoints/`): `lay_checkpoint`, `return_to_checkpoint`
  (done at the next boundary), `keep_checkpoint`, `first_checkpoint`
  (the world as it was, to read or save), and `forget_checkpoints` when the world becomes another scene. The
  editor's Play and Stop use the same calls.
- Zones (`game_world/zones.rs`): `open_zone(level) -> LoadTicket`, `open_zone_as(zone, level)`, `close_zone(zone)`, `zones()`, `active_zone` /
  `set_active_zone`, `zone_of`, `move_to_zone`; the boot sets `AssetLevels`. A world no engine runs has a `SceneLoadHub` of its own
  (`loads_here`), landed at the call.
- Re-exports (`lib.rs`): `SceneFile`, `SerializationGoal`, `LoadReport`, `SerializationService`,
  `SerializationServiceError`, `serialize_subtree` / `instantiate_subtree`, `ComponentRegistration`;
  everything else (`StampSource`, `lay_stamp`, `ReportKind`) via the `khora_sdk::khora_data`
  re-export. `AssetStamps` (`khora-io`) is not reachable from the SDK — the bootstrap installs it.
- No engine mode: `khora_sdk::Activation` (re-export of `khora_core::agent::Activation`) is published as
  `Arc<Activation>` before `setup`; every family starts on, `activate`/`deactivate` are requests settled
  at the next frame boundary (`before_frame` is the app's last place before it). `DccService` is
  re-exported too. Scripts run only while `khora_core::script::SCRIPT` is on.
- Startup is engine first: an app files its heavy work by ticket (`IndexHub`, `SceneLoadHub`,
  `scripts::mount`) and waits on it through `Readiness` (`startup_ready` once, 60 s timeout). A mount filed in
  the bootstrap closure is compiled by the boot, so `setup` can attach script behaviours by name.
- `run_default` loads its game by ticket, without a film:
  - loose `assets/` are indexed by an `IndexHub` `Open`;
  - the default scene is filed with the `SceneLoadHub` (stamps from `AssetStamps`), and each
    `LoadReport` entry is logged when it lands;
  - its scripts are mounted in `setup`.

## Principles
- **The SDK is a façade** — the Scheduler, `BudgetChannel` and all `khora-*` internals stay
  hidden. Game code sees only the public API. Add a re-export only when game code genuinely needs the type.
- Prefer ergonomic builders (`Vessel::at(world, pos).with_component(..).build()`) and a clean `prelude`.
- `#[non_exhaustive]` on public enums/structs likely to grow; newtype IDs, no bare integers.
- **One way to add a value made in code, for every kind:** `GameWorld::add_asset<A>` stores it as `AssetRef::Made`
  when `AssetValueRegistration::of::<A>()` binds its kind, else returns `UnregisteredAsset` (a value no
  registration frees would leak). No per-kind `add_*` for stored values; `add_material` stays the inline form.
- `#![warn(missing_docs)]` is on — every public item needs rustdoc with a compiling `# Examples` block.
- Keep the gamedev profile ([`../../gamedev/`](../../gamedev/)) in sync: a public-API change should be
  reflected in the gamedev `sdk-guide.md` and skills.

Check what each re-export pulls in.

## Skills
- [`add-a-component`](../skills/add-a-component/SKILL.md) — when surfacing a new component to game code.
- [`build-and-test`](../skills/build-and-test/SKILL.md) — verify (`cargo build` + `cargo test --doc` for examples).
