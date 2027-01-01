---
name: create-plan
description: Turn a research artifact into a precise, phase-by-phase implementation plan under docs/plans/. The plan is the source of truth the implementation follows and the second (high-leverage) human review point. Use after research-codebase, before writing code.
---

# Create an implementation plan

Goal: a plan precise enough that
implementation is mechanical and a reviewer can catch mistakes by reading ~200 lines instead of ~2000
lines of diff.

## Steps
1. **Consume the research.** Start from the `docs/research/AAAA-MM-JJ_topic.md` artifact. If a needed fact
   is missing, dispatch a research subagent to fill the gap — don't guess.
2. **Design the change** against Khora's constraints (`RULES.md`, the domain docs of the crates it touches). Name the
   CLAD layers touched and confirm the change respects the descent (no cycles, HOW-not-WHAT, Lane/Agent
   boundaries).
3. **Break into verifiable phases.** Each phase is independently compilable and testable.
4. **Write the plan artifact** and surface it for review.

## Output artifact
Write `docs/plans/descriptive-name.md` containing:
- **Context** — why this change; the problem and intended outcome (link the research artifact).
- **Phases** — ordered; for each: the exact files to edit, the specific edits, new symbols/signatures,
  the **file and folder of every new type and module** (decided with [`conventions.md`](../../conventions.md)
  *Before you write*: one primary type per file, beside its siblings, a shared record reused), the
  **book pages** (`docs/src/…`) the phase updates, a **Tests** table (test name · what it asserts — the `test-writer` subagent's input, written before any
  code), and the **verification** for that phase (`cargo xtask check`, a smoke run, a bench).
- **Out of scope** — what this change deliberately does not do.
- **Status** — a checklist the implementation phase updates in place (intentional compaction).

## Rules
- This phase writes **only** the plan artifact — no source edits yet.
- Reuse existing patterns the research surfaced (cite the precedent `file:line`); prefer the matching
  `add-a-*` skill over inventing a new shape.
- **Minimal changes** — plan the fix that was asked for; don't fold in adjacent refactors.
- **Human review gate**: get the plan reviewed before implementing. Corrections here are cheap.
- The plan is scratch: never committed, deleted once the work has landed. Anything durable goes to the code's
  comments, the book or `knowledge/`.
- Implement with [`../implement-plan/SKILL.md`](../implement-plan/SKILL.md).
