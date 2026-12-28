# Stamps

A **stamp** is a piece of a scene written down once and placed many times: a
guard with its sword and its shield, a torch with its light. Each placement is
an **imprint**, and an imprint stays **linked** to its stamp — edit the
stamp and every imprint follows, except where an imprint said otherwise.

This page explains what a link is, what an override is, and how Khora keeps
the two straight through saves and edits. For the clicks, see
[How-to: work with stamps](../how-to/work-with-stamps.md).

---

## A link, not a copy

A stamp is a `.kstamp` file: a scene file — compact encoding — holding one
subtree. Placing it in a scene does not paste that subtree in. The scene keeps
the imprint **collapsed**: a link to the stamp, and the imprint's
differences from it. Loading the scene **expands** each link from the stamp
*as it is now*; saving collapses it back.

<div class="kp-figure-frame">

{{#include ../images/persistence/stamp-link.svg}}

</div>

So a stamp edit reaches every imprint on its next load — every field the
imprint did not override — and a scene full of guards stays small: each guard
is a link and a handful of values.

The stamp's own copy in memory is only a cache of its file. An imprint links
to it by uuid, which keeps nothing alive: once nothing names the stamp, its copy
sleeps and is freed like any asset nothing wants (see
[Assets — what stays in memory](./assets.md#what-stays-in-memory)), and the next
use — a load, a save collapsing an imprint, a revert — reads the file again.

## Identity inside an imprint

Two imprints of the same stamp hold the same entities — two swords, two
shields — and each needs its own identity: a save must be able to say *this*
guard's sword broke. An entity inside an imprint is never given a stored id.
Its id is **derived**: `within(imprint root, its id in the stamp)`.

<div class="kp-figure-frame">

{{#include ../images/persistence/persistent-id.svg}}

</div>

The same imprint yields the same ids on every load, two imprints never
share one, and nested imprints compose: a lantern stamp inside the guard
stamp gives `within(within(guard, lantern), flame)`. A reference to an
imprint's member — a script holding the guard's shield — survives the
stamp being edited, because the id depends only on where the member sits,
not on what the stamp looks like today.

## Overrides

An imprint's differences from its stamp are its **overrides**. They are
recorded exactly the way a [game save](./saves.md) records its differences from
a level — the same [sheet](./saves.md#a-sheet-over-a-level), the same three-way
merge — so the rules are the same:

| The imprint… | Recorded as | When the stamp changes |
|---|---|---|
| changed a value | the value, beside a digest of the stamp's then | the imprint keeps its value; the stamp's other values reach it |
| added a component | the component | it stays |
| removed a component | its name | it stays removed |
| deleted a member | the member's id | it stays deleted |
| reordered children | each child that moved, after the sibling it follows | the moved ones keep their place; the others follow the stamp |

One case takes a part back: you moved a part of the imprint under something of your
scene, and the stamp now hangs what holds that thing from this very part. Each would
hang from the other. The part goes back where the stamp has it, and the load says so
(`MergeRefused`).

Two things are never overrides, because every imprint has its own by nature:

- **where the imprint stands** — its root's position, rotation and parent;
- **the link itself** — the `Imprint` component that names the stamp.

Scaling the root is an override: it changes what the stamp looks like, not
where it is.

A value is overridden **as one**: move a member along `x` and its whole position is the
imprint's, `y` and `z` included. A position made of an axis from the stamp and two from
the imprint would be a place neither of you chose.

A copy a game makes while it runs is an imprint too. In the player's save it is a link and
its sheet, as in a scene, so correcting the stamp corrects the copies in every save.

## Seeing and editing overrides

The inspector shows an imprint against its stamp:

<div class="kp-figure-frame">

{{#include ../images/editor/inspector-stamp.svg}}

</div>

- the **imprint band** names the stamp — "Imprint of", or "Part of an
  imprint of" on a member — and links to it;
- a **dot** marks every overriding field (all three axes of a position together), and the arrow at the row's end puts
  the stamp's value back;
- a card notes how many fields it overrides, or that the imprint **added** it;
- a component the stamp has and the imprint removed shows as a **removed**
  row, with Restore.

Every override can go two ways. **Revert** throws it away and takes the
stamp's value. **Apply** writes it into the stamp file — one field, one
component, or the whole imprint at once — and every other open imprint of
that stamp is brought onto the new stamp immediately, keeping its own
overrides.

Applying the whole imprint never writes where it stands — the root's
placement and every member's parent belong to the imprint. A component or a
field applied alone is written as named, a parent inside the stamp included.
Apply refuses a parent that is not one of the stamp's members; any other
reference to an entity outside the stamp is written as naming none.

## When a stamp cannot be read

A link is only as good as the file it names:

- **Loading** a scene whose stamp is missing, unreadable, or links back to
  itself fails — atomically, so the world is left as it was — and says which
  stamp. A half-expanded scene would be worse than none.
- **Saving** never fails for that reason: an imprint whose stamp cannot be
  read is written whole, as plain entities, and the save reports it
  (`WrittenWhole`, on its root). The other imprints stay links. It becomes a link
  again the next time it is saved with its stamp readable.

## Next steps

- [How-to: work with stamps](../how-to/work-with-stamps.md) — create,
  place, override, apply, revert.
- [Scenes and game saves](./saves.md) — the other difference Khora records,
  and the merge both use.
- [Serialization](./serialization.md) — records, persistent ids, encodings.
