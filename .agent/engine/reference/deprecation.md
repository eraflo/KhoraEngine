# Deprecation / cleanup — reference

Domain knowledge for behavior-preserving modernization. Consulted when a task removes dead code, collapses
deprecated APIs, or de-crufts — never a feature change.

## Scope
Dead-code removal, deprecated-API collapse, stale-pattern fixes, unused-import/warning cleanup,
consolidating duplicated logic — never a feature change.

## How to work
- Prove a symbol is truly unused (no caller, no re-export) before deleting it.
- Unused is not useless: an engine's callers are also the games and the subsystems to come. Keep what a developer can use
  (math, 2D, utilities, widgets, metrics) or a planned subsystem needs (Khora's own physics), with its reason in
  `xtask/tests/layout_allow.txt`. Delete what another path replaces, an exact duplicate, a leftover; in doubt, ask.
- One concern per change; keep diffs minimal and reviewable.
- Don't "helpfully" refactor adjacent code the task didn't ask for.
- Match the surrounding code's idioms, comment density, and naming.
- Respect the boundaries in [`../RULES.md`](../RULES.md) §9 — never touch generated wrappers, `target/`, or vendored code.
- Comments must be self-contained — never reference ephemeral plan steps (no "D0/D1", "System A/B", "faute #N").

## Skills
- [`build-and-test`](../skills/build-and-test/SKILL.md) — `cargo build` (zero warnings) + clippy + tests.

## Verify
`cargo gate` (zero warnings, clippy clean, no regressions).
Removing code that *looks* dead but is wired via `inventory`/`register_flow!` is a real risk — confirm
registration sites before deleting.
