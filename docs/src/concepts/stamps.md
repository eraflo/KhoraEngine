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
differences from it. Loading the scene **expands** each link from the stamp;
saving collapses it back.

<div class="kp-figure-frame">

{{#include ../images/persistence/stamp-link.svg}}

</div>

So a stamp edit reaches every imprint — every field the imprint did not
override — in the scenes that are closed, when they load, and in the one that is
running, [between two frames](#an-edited-stamp-reaches-its-imprints). And a scene
full of guards stays small: each guard is a link and a handful of values.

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

In a running world, an imprint's root carries the component `Imprint`, naming the
stamp, and each entity under it a `Member`: the root of its imprint, and its id in the
stamp. So the engine knows what belongs to an imprint without opening the stamp. A
member you drag elsewhere in the scene stays a member. A part you duplicate on its
own is not one: it is a plain entity. Neither component is saved in a scene, where
the link already says it.

**Detaching** an imprint takes both off: its entities stay, plain ones from then on, and
no edit of the stamp reaches them. Only a whole imprint is detached, not one that is
part of another; an imprint inside the one detached goes on alone.

### A stamp is read once

A level may hold a thousand imprints of one stamp. The stamp is laid out and its values
read a single time, under its own root; each imprint then takes that same result with other
ids, and its differences go over it. What changes from one imprint to the next is only who
is who. Saving does the same the other way: the stamp is read once, and each imprint is
compared with it under its own ids.

Written down: let *L(S, r)* be the stamp *S* laid under the root *r*, *s* the stamp's own
root, and *φ* the renaming that sends *s* to *r*, each other entity from `within(s, i)` to
`within(r, i)`, and the members of a nested imprint along with its root. Then

> *L(S, r)* = *φ*( *L(S, s)* )

*Why.* Laying and reading use an id only to tell whether two are the same, and *φ* never
sends two ids to one. Renaming before or after therefore gives the same entities, the same
values and the same report, each under its new name.

*It costs what differs.* Reading a value costs far more than renaming it, and most values
name no entity: every imprint shares those, uncopied. For *n* imprints of a stamp of *m*
values, *m* values are read instead of *n* × *m*. What an imprint changed is still read for
each.

## An edited stamp reaches its imprints

Save a stamp while a scene that uses it is open, or running, and its imprints follow.
No reload is asked, and nothing you selected or named is lost.

<figure class="kp-steps">
<div class="kp-figure-frame">

{{#include ../images/persistence/stamp-followed.svg}}

</div>
<ol class="kp-steps-text">
<li><strong>The guards stand on revision 1.</strong> Both were laid from the stamp as it was then, and the engine holds that revision. Guard B has a health of its own, 150.</li>
<li><strong>The file is saved.</strong> A helmet is added, the health goes to 120. The revision held is marked as behind its file; the guards do not move yet. A scene saved now loses nothing.</li>
<li><strong>Compared, off the frame.</strong> The two revisions are compared once per stamp, however many imprints there are: a helmet more, and a health from 100 to 120.</li>
<li><strong>Every imprint, at one boundary.</strong> Between two frames all the guards take the helmet. A takes 120, B keeps 150. The entities stay the same ones.</li>
<li><strong>Or the file does not read.</strong> The guards stay on the last revision that read, and the Problems tab names the file. Saved whole, they follow it.</li>
</ol>
</figure>

**One revision per stamp.** The engine holds, for each stamp in use, the revision the
world's imprints were laid from (`StampRevisions`). Whatever lays an imprint, saves one
or shows its overrides reads that revision, never the file directly. Otherwise a stamp
edited a second ago would look like a difference of every imprint: a member just added
to it would be saved as one the scene had deleted.

**What moves.** Only what differs between the two revisions is written, by the rules of
[overrides](#overrides): what an imprint made its own stays. A stamp inside a stamp
counts: the outer imprints follow too. When the edit takes away something an imprint had
changed — a member, or a component — the change goes with it, and the Problems tab
says so. What you hung yourself under a member that goes stays, at the root of the scene.

**The same as opening the scene again.** Following gives the world that saving the scene
and opening it beside the new files would give, without touching the entities that stay.
One case is settled that way, at once for the whole scene: two imprints, each with a part
hung under the other's, that the edit would hang from one another.

**All or nothing.** Every imprint of every edited stamp moves at the same boundary, or
none does: no frame shows half of them. A stamp that does not read, contains itself or
names a component this build does not know is set aside, reported, and does not hold
the others back. It is tried again when a file of the project changes or the project's index is built
again: what it lacked — a stamp made beside it, say — may be there then.

**A stamp that is part of a file.** The scene of a glTF is a stamp too, with an id of its
own. Exported again, the glTF is what changes: the engine takes every stamp read from
that file as changed with it.

**Play, then Stop.** Stop brings back the world as it was at Play, on the revisions of
that moment. They come back with it, so a stamp edited while playing is followed once
more after Stop.

### The rule, written down

Write *S₀* for the revision held, *S₁* for the file, and *W* for the world's entities of
one imprint. ⊖ and ⊕ are those of a [sheet](./saves.md#a-sheet-over-a-level). Following
the stamp gives

> *W′* = (*W* ⊖ *S₀*) ⊕ *S₁*

1. *Nothing of the imprint's own is lost.* What *W* changed is in *W* ⊖ *S₀*, and laying it over
   *S₁* follows the sheet's rules, conflicts included.
2. *An imprint left alone becomes the stamp.* If *W* = *S₀*, the sheet is empty and *W′* = *S₁*.
3. *A file put back is undone.* For an imprint left alone, going from *S₀* to *S₁* and back
   gives *S₀*.
4. *It costs what differs.* Let *D* be the components on which *S₀* and *S₁* differ. Outside
   *D*, both revisions hold the same value, so ⊕ gives back what *W* already holds: neither
   read nor written. The work on the frame is in proportion to |*D*| times the number of
   imprints, not to the size of the stamp. When an entity comes, goes, or hangs elsewhere, the
   parents and the order of the whole imprint are read as well.

## Overrides

An imprint's differences from its stamp are its **overrides**. They are
recorded exactly the way a [game save](./saves.md) records its differences from
a level — the same [sheet](./saves.md#a-sheet-over-a-level), the same three-way
merge — so the rules are the same:

| The imprint… | Recorded as | When the stamp changes |
|---|---|---|
| changed a value | the value, beside a digest of the stamp's then | the imprint keeps its value; the stamp's other values reach it |
| changed a list | the list, beside the stamp's then | the two are [merged by their elements](./saves.md#a-list-both-changed) |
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
component, or the whole imprint at once — and every imprint of that stamp then
follows the file, as after any other edit of it, keeping its own overrides.

Apply is refused while the file is newer than the revision the imprint stands on: writing
the whole imprint would put older values back over the edit. It passes once the imprints
have followed, a few frames later — or once the file reads again.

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
- **Loading a game** fails the same way, and the player may choose to
  [go on without it](./saves.md#when-a-mod-is-gone): the imprint sleeps, and is whole again with
  its stamp.
- **Saving** never fails for that reason: an imprint whose stamp cannot be
  read is written whole, as plain entities, and the save reports it
  (`WrittenWhole`, on its root). The other imprints stay links. It becomes a link
  again the next time it is saved with its stamp readable. Until then it does not
  follow its stamp: nothing says what in it the file changed.

## Next steps

- [How-to: work with stamps](../how-to/work-with-stamps.md) — create,
  place, override, apply, revert.
- [Scenes and game saves](./saves.md) — the other difference Khora records,
  and the merge both use.
- [Serialization](./serialization.md) — records, persistent ids, encodings.
