---
name: implement-plan
description: The checklist of one step of a plan in docs/plans/, from reading it to the report the owner checks. Use for every step of a validated plan, and after a summary of the conversation, to find where the step stands.
---

# A step of a plan

1. **Read** the step in `docs/plans/<name>.md` and its *Status*, the domain doc of each crate it changes (the table of
   [`SOUL.md`](../../SOUL.md)), and [`conventions.md`](../../conventions.md), *Before you write*. The plan is the source of truth:
   when the code contradicts it, stop and amend it with the owner.
2. **Tests.** New behaviour has a test that fails before the code. Who writes it is on trial: the
   [`test-writer`](../../agents/test-writer.md) for one step, yourself for the next; the *Status* says which. A refactoring adds
   none: the existing tests judge it. Never edit or delete a test a subagent wrote: if one looks wrong, say so.
3. **Code** exactly what the step says. Clean what you pass through in the crates you change: dead code, copies.
4. **Check**: `cargo xtask check`.
5. **Break it**: the [`test-breaker`](../../agents/test-breaker.md), with the plan and the diff. Fix what it finds. Send it again only
   on a serious find (wrong value, loss, panic); a minor one is fixed without another round. On a refactoring, one
   round, comparing with the last commit. What is out of scope goes in the report, not in the step.
6. **Docs** in the same change: the book's page, the domain doc, `knowledge/MEMORY.md` when the state changed.
7. **Gate**: `cargo gate` once, in the background; `cargo xtask smoke` when a frame or a boot changed; the benches when
   the data layer, a load or a hot path did; a few mutants when the engine gained logic ([`build-and-test`](../build-and-test/SKILL.md)).
8. **Status**: tick the step in the plan, with what differs from it and why, and what is left.
9. **Measure**: `node .agent/engine/installer/bin/khora-ai.mjs measure --record "<subject of the commit>"`.
10. **Report and stop**: what was done, what the breaker found, which existing tests changed and why, the gate's result,
    what is left open, the commit message. Wait for the owner before the commit and before the next step.

Every subagent's brief names the files, the goal, what is already ruled out, and *Before you write*.
Never call a step done while a test fails or something was skipped: say it.
