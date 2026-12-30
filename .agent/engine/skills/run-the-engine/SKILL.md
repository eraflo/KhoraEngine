---
name: run-the-engine
description: Launches the engine to see a change running — the editor or the sandbox demo. Use when asked to run, start, or visually confirm the engine, or to check a render/gameplay change in the real app (not just tests).
---

# Run the engine

| Target | Command | Use for |
|---|---|---|
| **Sandbox** (demo game) | `cargo run -p sandbox` | Render/gameplay checks, frame-loop validation. Primary. |
| **Editor** | `cargo run -p khora-editor` | Editor panels, gizmos, scene authoring, grid. |
| Runtime player | `cargo run -p khora-runtime` | Packed-asset player (needs a built pack). |
| Hub | `cargo run -p hub` | Project manager / launcher. |

## Check both after a change

`cargo xtask smoke` builds the sandbox and the editor, runs them one at a time (50 s and 78 s), closes each
window as its close button does, and says whether the runs are clean. It fails on a WARN, ERROR, panic or
Vulkan validation line that `xtask/smoke.toml` does not know, on an early exit, and on a crash or a hang at
shutdown. It also prints the frames counted (up to the DCC's last decision) and the work time per frame. Logs stay in `target/smoke/`.

- `--only sandbox` / `--only editor` runs one; `--secs 20` changes how long.
- It takes over two minutes plus the build: run it in the background. It opens real windows; leave them alone.
- An unknown line is a problem to fix. Add it to `xtask/smoke.toml` only when it is known and accepted, with its
  reason in `why`; delete the entry of a line reported as no longer seen once its cause is gone.
- The shutdown is checked on Windows only; elsewhere the application is ended by force and the command says so.

## Sandbox controls
Right-mouse + drag = look; WASD = move; Space = up; Shift = down.

## What to confirm
- Window opens, scene renders (sandbox spawns a plane, sun light, point light, and colored spheres).
- **No Vulkan validation errors** in the log, clean frame loop (`cargo xtask smoke` checks it).
- For editor: panels dock, gizmos draw, the grid shows (editor enables `GridConfig`; sandbox leaves it off).

Logging is `env_logger` (`RUST_LOG=info` by default). If the app fails to start, report the actual error;
don't claim success you didn't observe.
