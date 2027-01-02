---
name: build-and-test
description: The commands that verify an engine change, where their time goes, and what must hold before a commit or a push. Use to build, test, lint, bench or check the engine, or to prepare a release.
---

# Build and test

## Commands

| Need | Command |
|---|---|
| **After writing a file** — the per-file convention checks, no compile, under a second | `cargo xtask lint-file <files…>` (prints `path:line: check: message`; exit 1 on a finding) |
| **Before a report** — what changed since the last commit: format, conventions, clippy, docs, tests; short output, logs in `target/check/` | `cargo xtask check` (`--no-tests` leaves the tests out) |
| **While iterating** — the tests you are working on | `cargo t -p <crate> [filter]` (nextest, `--all-features`) |
| **When the change is done** — what CI checks, stops at the first failure | `cargo gate` (fmt → feature unification → clippy → docs → nextest → doc tests) |
| **After a gate that failed** | `cargo gate` again: it skips each step that passed on the same tree (`--fresh` runs everything) |
| **After a change to a lane, a shader or the GPU backend** — small scenes against their reference images, under a minute (Windows) | `cargo t -p khora-sdk reference_images` |
| **After a change in `khora-infra`'s graphics, or before a release** — the same scenes on this machine's card, a few seconds | `KHORA_RENDER_ADAPTER=native cargo t -p khora-sdk reference_images` |
| A change to the book (`docs/src`) or the site (`docs/site`) | in `docs/site/`: `npm ci`, then `npm test && npm run build` (links validated) |
| **Both apps run clean** — sandbox then editor, logs against `xtask/smoke.toml`, over 2 min | `cargo xtask smoke` (`--only sandbox`, `--secs 20`; see `run-the-engine`) |
| Run an app | `cargo run -p sandbox` / `-p khora-editor` / `-p khora-hub` |

Scope a targeted run to the crate you changed. After a change, a run relinks the test binaries of every
crate it selects that depends on the change: `-p khora-lanes` relinks the lanes' tests (about 1.5 min),
a workspace-wide run relinks agents, SDK, editor and hub too (about 6 min).

## Rhythm — where the time goes

- After each file you write, the Claude Code hook runs `cargo xtask lint-file` on it and hands you its
  findings (`.agent/engine/hooks/lint-file.md`); fix them before moving on.

- While iterating, run **only** `cargo t -p <crate> [filter]`. No clippy, no full suite: clippy compiles
  in check mode and shares nothing with a test build, and the full suite is the gate's job.
- Run `cargo gate` **once**, when the phase is done — not after each fix. It costs 10–15 min after a
  change low in the stack (a test build of the whole workspace, plus about 2 min of doc tests that
  rustdoc recompiles on every run). A failing gate means fixing, checking the fix with `cargo t -p …`,
  then one more gate.
- The gate skips a step whose files have not changed since it passed, and says so. A page edited after the
  gate runs only `xtask`'s tests again; `git add` of a **new** file runs every step (`cargo xtask check` adds
  them for you). How it decides: the book, *contributing/setup.md*, "The gate".
- Never wrap a build in `timeout` or a tool time limit: a killed link throws the whole build away. Run a
  long build in the background instead.
- Never build while a subagent builds: two cargo processes serialise on the lock.

## Definition of done
- `cargo gate` green: formatted, zero warnings, every test and doc test passing. Report the live counts.
- For GPU work, also run `cargo xtask smoke` once (no unknown log line, clean shutdown), and look at the scene with `cargo run -p sandbox`.

## Before a push
Never without the owner's word, nor from `main`. Then, besides the above:
1. The [`security-auditor`](../../agents/security-auditor.md) on the diff. A secret ever committed is **revoked**, not just deleted.
2. The book and the rustdoc say what the public API does; the site builds when `docs/` changed.
3. The summary names what was skipped.

## Mutation tests
`cargo mutants` changes the new code one place at a time and names the changes no test notices. Once per step
that adds logic to the engine, in the background, machine otherwise idle, on about 8 mutants (3 min to build, then
about 50 s each at two jobs; 12 took 13 min). Take a random shard, `n` being the count of `--list` over 8:

```sh
git diff HEAD -- 'crates/*/src' > <scratch>/step.diff
cargo mutants --list --in-diff <scratch>/step.diff --all-features
cargo mutants --in-diff <scratch>/step.diff --shard <k>/<n> --all-features --test-tool nextest --test-package <crate> --jobs 2 -o <scratch> -- -E '<the tests that watch this code>'
```

A `MISSED` line is a missing test, or a change that changes nothing: read it before writing the test.

## Unstable tests
The gate runs its failed tests again alone, three times each (when fewer than 20 failed). One that passes 3/3 is
listed as **unstable** and lets the gate pass. For each one listed:
1. Name it in your report, with its counts. Never call such a gate simply green.
2. Look for an open issue with the `gh issue list` command the gate prints.
3. Read the draft in `target/gate/unstable/`, remove anything private left in it (the repository is public), and
   show it to the owner: a new issue, or a comment on the open one. Publish only on their yes.

## Reference images
A test of `khora-sdk`'s `reference_images` that fails says the picture changed. **Never accept a picture
yourself:** the reference is the only witness of what the engine should draw.
1. Look at `target/render/<scene>/compare.png` (expected, drawn, difference x16) and find what in your change
   explains it. A refactor changes no picture: a difference there is a bug, however small.
2. When the change was meant to alter the picture, show `compare.png` to the owner and say why it changed. Run
   `cargo xtask accept-render <scene>` only on their yes, for the scenes they saw.
3. Never widen the bars, nor change a scene, to make it pass.
How it works: the book, *contributing/setup.md*, "The reference images".

## Benches
At the end of a step that touches the data layer, a load or a hot path, before its commit, on a quiet machine:
1. `cargo xtask bench` (minutes; a filter runs some alone). It runs each bench on the last commit and on the
   working tree, seconds apart, and lists what moved. `--against <commit>` compares with another.
2. Report what is slower, what was not aimed at included; explain it or fix it.
3. `cargo xtask bench --record "<subject of the commit>"` once the code is final, and commit under that subject, the
   lines with it. Never the number of a step: its plan is deleted, and the next one uses it again. Never edit a line
   already there, and never conclude from two lines of different runs: the machine's pace moves by half.
A bench prepares its world inside its own `bench_function` closure: the gate runs each bench in a process of its
own, and a setup outside would run in all of them.

## When tests fail
Report the failure honestly with the output. Investigate the root cause before patching; never paper over
a failing test by ignoring it. If a step was skipped (e.g. you didn't run the sandbox), say so.
