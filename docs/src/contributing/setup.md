# Setting up a dev environment

This is the ordered getting-started for working **on** the engine. By the end you
will have a clean build, a green test run, and the sandbox, editor, and docs all
running locally.

## Prerequisites

- **Rust toolchain.** The minimum supported Rust version (MSRV) is **1.95**. CI
  enforces it with a dedicated `cargo check` on 1.95, so anything newer than the
  stdlib/language surface of 1.95 will fail the build. Install with
  [`rustup`](https://rustup.rs); `stable` is fine for day-to-day work as long as
  your change still compiles on 1.95.
- **System libraries (Linux).** The audio, windowing, and UI backends need native
  dev packages. On Debian/Ubuntu:

  ```bash
  sudo apt-get update
  sudo apt-get install -y libasound2-dev pkg-config libgtk-3-dev \
      libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev
  ```

  Windows and macOS need no extra system packages for a default build.

## 1. Clone and build

```bash
git clone https://github.com/eraflo/KhoraEngine.git
cd KhoraEngine
cargo build --workspace
```

The first build compiles the full graphics/physics/audio stack and takes a while;
later incremental builds are fast.

## 2. Run the tests

The primary check is the gate — what CI runs, with CI's flags. It needs two
cargo tools, installed once:

```bash
cargo install cargo-nextest cargo-hakari --locked
```

```bash
cargo gate
```

This must be green before you start changing things — it tells you the tree is
healthy on your machine. (CI runs the same suite cross-platform via
`cargo nextest`; see [Workflow](./workflow.md).)

## 3. Run the sandbox

The sandbox is a small example game that exercises the engine directly through
the SDK — the quickest way to see a frame loop running:

```bash
cargo run -p sandbox
```

Watch the console: the frame loop should be clean, with no GPU validation errors.

## 4. Run the editor

```bash
cargo run -p khora-editor
```

For the full author-time loop, the editor needs the **runtime** binary on disk so
its "Build Game" feature can stamp it onto a project. The convenience alias builds
editor and runtime in debug and then launches the **hub** (the project manager /
engine launcher) in release:

```bash
cargo hub-dev
```

That alias is equivalent to:

```bash
cargo build -p khora-editor -p khora-runtime
cargo run   -p khora-hub --release
```

Use `cargo hub-dev` rather than typing the chain by hand — without
`khora-runtime` present, the editor's "Build Game" step fails with
"khora-runtime binary not found".

A hub you build cannot sign in to GitHub. Sign-in uses GitHub's device flow
(scope `repo`, so the hub can create private repositories), and needs the hub's
OAuth client id, embedded at build time from `KHORA_HUB_GITHUB_CLIENT_ID`. Only
the release pipeline holds it, and the source has no fallback: a build without
it, debug or `--release`, fails at sign-in with a message pointing to the
official release binaries. The token is kept in `~/.khora/credentials.json`
(owner-only on Unix), checked at startup, and deleted when GitHub refuses it or
on disconnect.

## 5. Serve the documentation

This book is built into a website by [Astro Starlight](https://starlight.astro.build/),
in `docs/site/`. With [Node.js](https://nodejs.org/) 22.23.4 or newer, serve it
with live reload (a page you edit under `docs/src` reloads):

```bash
cd docs/site
npm ci
npm run dev
```

`npm test && npm run build` checks it the way CI does, every internal link
included. The site is published from `main` at
<https://eraflo.github.io/KhoraEngine/>.

## Tooling you'll use

- **`cargo xtask`** — the workspace build-automation entry point. `cargo gate`
  (`cargo xtask gate`) runs the full local gate ([The gate](#the-gate)) — run it
  before opening a pull request; `cargo xtask check` checks only what you
  changed since the last commit, in a minute or two; `cargo t -p <crate> [filter]`
  runs a subset of the tests while you iterate. Other subcommands cover assets (`cargo xtask assets pack`)
  and regenerating the AI doc wrappers.
- **`cargo hub-dev`** — the contributor dev loop described above (build editor +
  runtime, launch the hub).
- **The hub** — the project manager / engine launcher; `cargo hub-dev` builds and
  runs it for you.

## The gate

`cargo gate` runs nine commands, the fastest failure first, and stops at the
first that fails: format, the feature unification (two commands), clippy, the
docs, the tests, the benches as smoke tests, `xtask`'s own tests,
the doc tests. It ends with the time of each.

The docs are built in an empty `target/doc`: the gate moves the last one aside
and deletes it while it works. The files all crates share there, such as the search index, grow each time
a crate is documented again, and rustdoc rewrites them after every crate: in a
folder left to grow the docs took 648 s, from an empty one 52 s. If your own
`cargo doc` becomes slow, run `cargo clean --doc`.

**A command that passed is not run again on the same files.** When a command
passes, the gate leaves a receipt in `target/gate/`: a digest of everything the
result depends on. The next gate skips a command whose digest is unchanged, and
says so. The digest covers:

- every file git tracks, or does not track and does not ignore: its path, its
  content, and whether it is tracked, as some tests read only what is; and the
  ignored files among the sources, as cargo would compile a module in a folder
  named `debug/`, which `.gitignore` leaves out;
- the cargo and rustfmt configuration in the folders above the repository, and
  in cargo's home folder;
- the versions of rustc, cargo, nextest and hakari, and the exact command;
- the environment variables a build or a test reads (`CARGO*`, `RUST*`,
  `CLIPPY*`, `NEXTEST*`, `KHORA*`, `WGPU*`, `VK_*`, the C compiler's).

Each command's digest covers only the files it reads. After an edit of a page
(`docs/`, `.agent/`, `benchmarks/`, `README.md`), only `xtask`'s own tests run
again, as they check the pages; after an edit of `xtask`, the engine's tests
do not. Any other edit runs every command again. So does `git add` of a new
file: stage it before the gate. Committing what is staged changes nothing. A
command whose files change while it runs leaves no receipt. What the digest cannot see is the rest of the machine: after a graphics driver
or system update, run `cargo gate --fresh`, which runs everything. So does a gate
where the `CI` variable is set.

**A test that fails only under load does not fail the gate.** When fewer than 20
tests fail, the gate runs them again alone, three times each. One failure there,
and the gate fails. A test that passes all three is *unstable*: the gate passes,
lists it at the end, and lists it again on each run that skips the command. It is
still a defect, often a race that only a busy machine shows. The gate drafts an
issue for each in `target/gate/unstable/`, with the failure's text, and prints the
commands to look for an open issue, then to publish the draft. It publishes
nothing itself: read the draft first, the repository is public.

## The reference images

A change can break what the engine draws and still pass every other test. So the
tests also draw a few small still scenes, with the whole engine and without a
window, and compare each with a picture kept beside its code:
`crates/khora-sdk/tests/it/reference_images/`, one module and one PNG a scene.
Together they run the shaders of `shaders/pipelines/`, all but the wireframe's.

- **Drawn on WARP**, the software graphics adapter that ships with Windows, so that
  the pictures are the same on every Windows machine. Elsewhere the scenes are not
  compiled.
- **Compared almost to the pixel.** An image passes when the mean difference is at
  most 0.1 out of 255, and at most 57 pixels, one in a thousand, are more than 1
  away. The first sees a whole image a little dimmer, the second a small thing that
  moved.
- **Drawn at a fixed level.** The DCC would choose the lanes by the time they take, and
  a software adapter is slow: each scene holds its families at a level, and an image
  counts only once each lane ran at its own, to its end.

`cargo t -p khora-sdk reference_images` runs them alone. When one fails, look at
`target/render/<scene>/compare.png`: the picture expected, the one drawn, and their
difference made 16 times stronger. On a pull request, CI keeps that folder as the
artifact `render-differences`.

**A change of the picture that is wanted is accepted by a person**, who looks at
`compare.png` first:

```bash
cargo xtask accept-render shadows
```

It draws nothing: it copies the image the failed test left over the reference, so what
is accepted is what was looked at. Commit the PNG with the change that explains it. A
scene without a reference fails too, and is accepted the same way.

When every scene fails at once and by little, suspect the machine before the change: a
Windows update can bring another WARP. Run the tests on the commit before to know.

**On your own graphics card**, on request: WARP goes through DX12, while a player's window
takes Vulkan first, so a fault of one driver or of the Vulkan path shows only there. Run
it before a release, and after a change in `khora-infra`:

```bash
KHORA_RENDER_ADAPTER=native cargo t -p khora-sdk reference_images
```

In PowerShell, set `$env:KHORA_RENDER_ADAPTER = 'native'` first, and remove it after. The
scenes are held to the same references, less tightly: a mean of at most 0.2, and at most
57 pixels more than 16 away. Two cards may round the edge of a hole or pick a mip level
differently, and be right both. A run that gets no Vulkan, or no card, fails and says so.
The images go to `target/render/card/<scene>/`: the one of
a card is never accepted as a reference. `cargo gate` judges on WARP whatever the variable says.

**Forward+ has no picture of its own.** It must draw what the lit forward lane draws, so
the lit scenes are drawn by both and held to the same reference. A shading change goes
into both shaders, or the second one fails.

**A new scene** is a module there with a `Scene`: a function that fills the world,
and the levels it is drawn at. Break what it is about, by hand, and see it fail: a
setting too weak to change the picture is not tested. Keep it still, small, and
about one thing, so that its failure names what broke. Do not accept a picture the
engine draws wrong: leave that part out, and file an issue.

## Keeping `target/` in check

What makes `target/` large is not the number of lines but the number of times the
whole engine is built and linked. Three settings keep that down:

- **No debuginfo in dev builds** (`[profile.dev] debug = 0`, dependencies too).
  The workspace links some fifty binaries, each with the whole engine, and on
  Windows each link wrote a PDB of over 100 MB. A panic still names its file and
  line (`Location` is compiled in); a backtrace names functions without lines.
  To debug, build with `CARGO_PROFILE_DEV_DEBUG=line-tables-only` (or `2`).
- **One feature set.** The workspace crates declare no optional feature, and
  the third-party dependencies build with one feature set each, unified by the
  `workspace-hack` crate that `cargo hakari` generates. So
  `cargo run -p khora-editor`, `cargo t -p <crate>` and `cargo gate` build the
  same engine, not one each. After adding or changing a dependency, run
  `cargo hakari generate` and `cargo hakari manage-deps`; the gate fails until
  you do.
- **No test build for a target without tests.** A target that holds no test
  sets `test = false` (`sandbox`, the `khora-runtime` binary, whose tests start it from `tests/it/`). The gate runs cargo's
  default test targets, which leave those out, then the benches as smoke tests
  (`--bench '*'`; `--all-targets` would build the left-out targets anyway, as
  an explicit selection overrides `test = false`). An `xtask` check fails if a test is written in a target
  marked `test = false`.

The rest is pruned at the start of each agent session by
`khora-ai.mjs sweep` (see `.agent/engine/knowledge/context.md`): incremental
caches unused for 3 days, stale side dirs (`miri`, a nightly clippy), then,
past 20 GiB, every incremental cache before the profiles themselves.
`cargo clean` resets everything.

---

Tree builds, tests pass, sandbox and editor run? Good. Next, take the
[architecture tour](./architecture-tour.md) before you start changing code.
