# Project structure

A **Khora project** is the directory the editor opens with
`khora-editor --project <path>`. It bundles the user's scenes, assets, gameplay
scripts, and an optional native Rust extension crate.

The Khora **Hub** is the only authoritative producer of new projects: it
materialises the layout below when a user creates a project. The editor and the
SDK consume the same layout — anything not documented here is not part of the
contract.

## Folder layout

```text
<name>/
├── project.json           # project descriptor (see "project.json schema")
├── README.md
├── .gitattributes         # scenes and stamps are merged by the editor (merge=khora)
├── .gitignore             # target/, the lock files (.khora/*.lock, dist/*.lock), IDE folders, OS and editor scratch files
├── saves.ron              # what the studio says of old saves (optional)
├── saves/                 # *.ksave of former versions, tried by Build Game (optional)
├── src/                   # native Rust extensions (created empty; see tier 2)
└── assets/                # runtime data (loaded by the engine)
    ├── scenes/            # *.kscene
    ├── textures/          # png, jpg, jpeg, tga, bmp, hdr
    ├── meshes/            # gltf, glb, obj, fbx
    ├── sounds/            # wav, ogg, mp3, flac
    ├── shaders/           # wgsl, hlsl, glsl
    └── scripts/           # Ergon modules, **/*.erg — the only folder compiled; main.erg is seeded
```

The hub creates every folder in this tree but the optional one, even when empty, so the editor's asset
browser can surface the canonical categories from day one.

The first time the editor opens a project, it writes
`assets/scenes/default.kscene` (a Main Camera + a Directional Light) so the user
has a viable scene to start from. See
[`scene_io.rs`](https://github.com/eraflo/KhoraEngine/blob/main/crates/khora-editor/src/scene_io/mod.rs).

Two kinds of file have no folder of their own:

- **Stamps** (`.kstamp`) are written wherever the author saves them — the
  asset browser's current folder, or the location picked in the save dialog
  when a subtree is saved from the scene tree. A stamp is a scene file of a
  subtree; scenes link to it by its asset id, which survives a move or rename
  made in the editor (the editor freezes it in `.khora/asset-registry.ron`). See [Stamps](../concepts/stamps.md).
- **Game saves** have no convention at all. `GameWorld::save_game` returns a
  `SceneFile` (magic bytes `KHORASAV`) and the game decides where its bytes go;
  the engine names no folder and no extension. Those a project keeps in `saves/` as `.ksave` files are
  [tried by Build Game](../concepts/saves.md#old-saves-tried-before-shipping). A save holds only the
  differences from its scene, so it is useless without the scene it names —
  see [Scenes and game saves](../concepts/saves.md).

## Three tiers of code

A Khora project layers three sources of behaviour, each with a different
lifecycle:

| Tier | Lives in | Compilation | Hot-reload | Cross-platform |
|------|----------|-------------|------------|----------------|
| 1. Engine built-ins | `khora-sdk` (linked into every binary) | n/a — engine is pre-compiled | no | pre-built per target |
| 2. Native Rust | `src/` + `Cargo.toml` (opt-in) | `cargo build --release` | no, requires rebuild | host-only in v1 |
| 3. Scripts | `assets/scripts/**/*.erg` (an `.erg` elsewhere is reported, not compiled) | by the engine, at startup — no toolchain | via the project's asset watcher | universal |

Tier 1 supplies the primitives (`Transform`, `Camera`, `Light`, `Mesh`, ECS
plumbing). Tier 2 extends them with custom Rust types when you need raw access to
internal APIs or compile-time guarantees. Tier 3 sits on top: gameplay logic
written in [Ergon](../concepts/scripting/index.md), compiled by the engine itself and
hot-reloadable at runtime — no Rust recompile to iterate. A behavior suspended
mid-body when its script is edited resumes in the new code where it can; see
[Scripting](../concepts/scripting/index.md).

A game can ship with any subset. **Tier 2 is opt-in**: a fresh project from the
hub has no `Cargo.toml` (its `src/` folder is created empty). Most games start
data-only (tiers 1 + 3) and stay there.

### Adding native code (tier 2)

The hub shows an **"Add Native Code"** button on any project without a
`Cargo.toml`. Clicking it scaffolds:

```text
<project>/
├── Cargo.toml      # depends on khora-sdk = "<engine_version>"
└── src/main.rs     # `fn main() { khora_sdk::run_default() }`
```

The generated `main.rs` is functionally equivalent to the pre-built
`khora-runtime` binary. To register custom components, agents, or lanes, replace
its body with a custom `EngineApp` impl.

## `project.json` schema

```json
{
  "name": "MyGame",
  "engine_version": "0.3.0",
  "created_at": 1714659000
}
```

| Field | Type | Source | Meaning |
|-------|------|--------|---------|
| `name` | `string` | Hub input, sanitised (alphanumerics, `_`, `-`, spaces → `_`) | Human-readable name. Distinct from the on-disk folder name when sanitisation changed it. |
| `engine_version` | `string` | Hub's available-engines dropdown | The Khora SDK release the project targets. Shown in the editor status bar and command-palette footer. |
| `created_at` | `u64` | Unix epoch seconds at creation | Informational; not used for runtime logic. |
| `allow_refused_saves` | `bool` | Written by hand, optional | `true` has Build Game go on when an [old save](../concepts/saves.md#old-saves-tried-before-shipping) is refused. |

The descriptor type is `ProjectDescriptor` in
[`crates/khora-hub/src/services/project.rs`](https://github.com/eraflo/KhoraEngine/blob/main/crates/khora-hub/src/services/project.rs) — private to the hub today, but
the JSON shape is the public contract. The editor reads `name` and
`engine_version` at startup
([`crates/khora-editor/src/main.rs`](https://github.com/eraflo/KhoraEngine/blob/main/crates/khora-editor/src/main.rs),
`setup`); other fields are ignored. Future fields are additive — old editors keep
working.

### What the editor reads today

- `name` — shown in the brand pill and status bar.
- `engine_version` — shown in the status bar (`Khora v<version>`) and the command-palette footer.
- `created_at` — read but ignored.

Obvious future additions (not yet part of the contract): `description`,
`default_scene`, `default_camera`, `engine_features`. The JSON is untyped on read,
so older project files keep working.

## Asset extensions

A file's asset kind comes from its extension. The one table is
`kind_for_extension` in
[`crates/khora-io/src/asset/extensions.rs`](https://github.com/eraflo/KhoraEngine/blob/main/crates/khora-io/src/asset/extensions.rs)
— it is the engine's, not the editor's, so a packed build classifies identically.
The index, the asset browser, the decoders and the size caps of the trust guard
all read it.

| Kind | Recognised extensions |
|------|-----------------------|
| Mesh | `.gltf`, `.glb`, `.obj`, `.fbx` |
| Texture | `.png`, `.jpg`, `.jpeg`, `.tga`, `.bmp`, `.hdr`, `.gif`, `.webp`, `.tif`, `.tiff`, `.dds`, `.exr` |
| Sound | `.wav`, `.ogg`, `.mp3`, `.flac` |
| Shader | `.wgsl`, `.hlsl`, `.glsl` |
| Material | `.mat`, `.kmat` |
| Scene | `.scene`, `.kscene` |
| Font | `.ttf`, `.otf` |
| Script | `.erg` (Ergon), `.kscript` |
| Stamp | `.kstamp` |

An extension the table does not list is the registered kind named like it,
lower-cased, when that kind has no row in the table: a game that declares the
kind `heightmap` (`register_asset_kind!`) indexes its `.heightmap` files, while
an engine kind is reached only by its listed extensions (an Ogre `.mesh` or a
Unity `.shader` is no asset). A kind is named in lowercase ASCII, so its files
can reach it, and never like an extension the table lists or one of no asset
(`.bin`, `.md`, scratch and backup files): the engine refuses such a kind at
boot, naming every one. A file of no kind — a README, a file with no
extension — is not indexed, nor are the files the operating system writes into
any folder (`Thumbs.db`, `desktop.ini`, `.DS_Store`), whatever their extension
names. A glTF's `.bin` is no asset either: it is its glTF's
external file, read by the glTF under the glTF's size cap, and packed in the pack's external-files table.

## Lifecycle

1. **Creation** — the user picks a name, engine version, and parent folder in the
   hub; the hub writes the layout above. It also seeds
   `assets/scripts/main.erg`, a real Ergon module that compiles and runs —
   it does nothing visible until a behavior it declares is attached to an
   entity.
2. **Open** — `khora-editor --project <path>` reads `project.json`, builds the
   project's VFS by scanning `assets/`, arms a filesystem watcher for hot reload,
   and populates `EditorState`.
3. **First open** — the editor writes `assets/scenes/default.kscene` if absent.
4. **Edit** — every save mutates files under `assets/`. The editor does not touch
   `project.json` or `src/` after creation. Hot reload picks up disk changes
   within one frame.
5. **Build** — `Build → Build Game…` runs the asset packer
   (`khora_io::asset::PackBuilder`) against `<project>/assets/` and stages a
   runnable output under `<project>/dist/<target>/`. The strategy depends on
   whether the project opted into native Rust:

   | Project state | Strategy | Result |
   |---|---|---|
   | No `Cargo.toml` (data-only) | Runtime stamp | The pre-built `khora-runtime` for the target is copied and renamed. |
   | `Cargo.toml` present | Cargo build | `cargo build --release` runs; the produced binary replaces the runtime stamp. |

   Either way, `data.pack` + `index.bin` + `manifest.bin` + `runtime.json` are
   emitted alongside the binary, which checks the pack's seal at startup. The runtime-stamp
   path is trivially cross-platform (a file copy from the hub's engine cache); the
   cargo path is host-only in v1.

---

*The `.kscene`, `.pack`, and `.kmat` formats these folders hold are documented in
[File formats](./formats.md). The asset pipeline behind them is the
[Assets](../concepts/assets.md) concept page.*
