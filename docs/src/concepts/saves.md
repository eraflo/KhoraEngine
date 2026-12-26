# Scenes and game saves

A game has two kinds of file, written by two different people. The **scene** is
what the author made in the editor. The **save** is what a player's game did to
it. Khora keeps them apart on purpose: a save never repeats the scene, it records
how the running world differs from it. This page explains that split, how a save
is loaded back, and why the result survives the author editing the scene
afterwards.

For the steps, see [How-to: save and load scenes](../how-to/save-and-load-scenes.md).
For how either file reaches the disk — records, names, encodings — see
[Serialization](./serialization.md).

---

## Two files, one world

<div class="kp-figure-frame">

{{#include ../images/persistence/scene-and-save.svg}}

</div>

| | Scene | Game save |
|---|---|---|
| Written by | the editor, from what the author placed | the game, while it runs |
| Holds | every authored entity and component | only what differs from its scene |
| Header magic | `KHORASCN` | `KHORASAV` |
| Names its scene | — | yes, by the scene's asset id |
| Runtime state | never | what the engine needs to resume — a script's fields, a body part-way through |
| Loaded with | `load_world` / `replace_world` | `load_game(save, scene)` |

The first consequence is size: a save in a level where the player moved three
things holds three things. The second is the one that matters — a save made
before the author's last patch still loads into the patched scene, and gets the
patch.

## What a save holds

A save is a `SaveRecord`, page-shaped like a scene, kept against the scene it
was taken from:

| Field | What it records |
|---|---|
| `base` | the scene the save was taken against, by asset id |
| `order` | every entity of the saved world, tree by tree, each parent's children in order — so siblings keep the order play left them in |
| `created` | the entities the game made; their ids come from the [created namespace](./serialization.md#pages-persistent-ids-provenance) — a system's entity keeps its named id |
| `destroyed` | the scene's entities the game destroyed |
| `removed` | the components the game removed from the scene's entities, **named** — a component the author adds to the scene later is not one the game removed |
| `changes` | every entity that differs from the scene, with the components that differ, **whole** |
| `before` | the scene's value, when the save was taken, of every component in `changes` |

A changed component is stored whole rather than as a patch of the fields that
moved. A patch cannot be read back reliably once the type changes: a field it
lacks is not a field the game left alone, and a name it carries may be one the
type has since given up. Whole values go through the same by-name reader as
everything else, so a component renamed or reshaped since the save is read as
today's type first, and compared second.

## Loading a save: a three-way merge

Loading takes the scene **as it is now**, and the save. For every component the
save changed, it reads three values through today's type — the scene's value
when the save was taken (`before`), the game's value (`changes`), and the
scene's value now — and decides field by field:

<div class="kp-figure-frame">

{{#include ../images/persistence/three-way-merge.svg}}

</div>

- a field the **game changed** loads as the game left it — even if the author
  changed it too: the player's game is what the save is for;
- a field the **game left alone** follows the scene as it is now, so the
  author's later edit reaches every save;
- an entity the save **created** is added; one it **destroyed** stays gone;
  a component it **removed** stays removed. An imprint a script
  [spawned](./scripting/writing.md#an-entity-named-before-it-exists) is saved as the
  entities it made, with its link, and loads as the stamp was when the save was
  taken — how a save keeps such imprints is being redesigned.

Two cases cannot be merged, and the load says so in its report instead of
failing:

- the game changed an entity the scene **no longer has** — the scene's removal
  wins, the change is dropped, and the report has a `RemovedFromScene` entry;
- a value names an entity neither the scene nor the save holds — it loads as a
  reference to nowhere, reported as a `DeadReference`.

The whole load is [atomic](./serialization.md#atomic-loading): if anything
cannot be read, the world is exactly as it was before the call.

## A sheet over a level

Picture the level as a drawing, and what the player did as a transparent sheet laid
over it. The sheet holds only the player's strokes. Change the drawing underneath, lay
the same sheet back, and the strokes are still where the player drew them, over the new
drawing.

`Sheet` (`khora_data::scene::sheet`) is that idea as a value: records in, records out, no
world and no file. `Sheet::between(level, world)` takes one, `sheet.over(level)` lays it
over the level as it is now and returns what the two disagreed on. It is finer than the
merge above, which game saves use: it compares value by value inside a component, and
knows what to do when both sides moved the same one. Game saves and imprints do not use
it yet.

A sheet holds:

| Part | What it records |
|---|---|
| `traits` | the values that differ, one column per component and value: `Transform`, `translation` |
| `drawn` | the entities the player's game made, whole |
| `added`, `removed` | the components it put on, or took off, the level's entities |
| `erased` | the level's entities that are gone; what hangs from one goes with it |
| `orders` | the children that moved among their siblings, each with the sibling it follows |
| `witnesses` | the components that have a check, whole, for a merge that check refuses |

**One value at a time.** A sheet looks into a struct, and into an enum that kept its
variant, down to values it treats as one: a number, a text, a list, an option, a vector,
a rotation. Two rotations are never mixed axis by axis: the mix would be no rotation.
Mark a field `#[component(whole)]` to have the sheet treat it as one value too.

**Both moved it.** Beside each value the sheet keeps a digest of what the level held.
When the level still holds that, the player's value comes back exactly. When it does not,
both sides moved the value, and the field's rule decides:

| Rule | From 100, the player at 130 and the level at 150 | For |
|---|---|---|
| keep (the default) | 130, and the report says `BothChanged` | a position, a name |
| `relative` | 180: the level's, plus the 30 gained | money, ammunition |
| `highest` | 150: the greater | a record, the furthest level reached |

Three types carry their rule wherever they are in a struct or an enum, so a game says
what a value *is*: `Gauge` (health, fuel: what is missing stays missing, so 130 of
damage stay 130 when the maximum rises), `Counter` and `Best`. They are in
`khora_core::merge`.

**A mix nobody made.** Two changes can each be right and be wrong together: a camera's
near plane from the player, past the far plane from the author. When a component's check
refuses the merged value for a reason neither side had, the player's whole component
comes back, and the report says `MergeRefused`. In the same way, two moves that would
hang two entities from each other are not both kept: the level's parent stands.

**A nudge is no change.** A settling body moves by less than anyone sees. A field's
`tolerance` says how much is nothing: a tenth of a millimetre for `Transform`. It is
measured from the level, so a slow drift is written once it passes it.

### The formal part

*This part is for readers who want the guarantees stated precisely.*

**Notation.** A record *R* gives each entity *e* its components, and each component *c*
its leaves: *R*(*e*, *c*, *p*) is the value at path *p*. *L* is the level when the sheet
was taken, *W* the world, *L*′ the level now. *h* is the digest: BLAKE3 cut to 128 bits,
over a form where every value starts with the tag of its kind and every list with its
length, floats by their bits, integers at one width, a map's entries in the order of
their own digests, and no type name. Two maps with the same entries are one value.

**Taking.** *S* = *W* ⊖ *L* holds, for each leaf present on both sides with
*d*(*L*(*e*, *c*, *p*), *W*(*e*, *c*, *p*)) > *t*<sub>c,p</sub>, the triple (*h*(*L*(*e*, *c*, *p*)),
*W*(*e*, *c*, *p*), *L*(*e*, *c*, *p*)), the last only for a rule that computes with it.
*t* is the tolerance (0 by default, where any other bits differ) and *d* the greatest
distance between two of the value's numbers; for a rotation, the angle, and the
difference in length.

**Laying.** For such a leaf, with *w* the sheet's value, *l* the level's former one and
*l*′ = *L*′(*e*, *c*, *p*):

> (*S* ⊕ *L*′)(*e*, *c*, *p*) = *w* when *h*(*l*′) = *h*(*l*), else *m*<sub>c,p</sub>(*l*, *w*, *l*′),

with *m*(*l*, *w*, *l*′) = *w* for keep, *l*′ + (*w* − *l*) held to the field's type for
relative, max(*w*, *l*′) for highest. A leaf the sheet does not hold is *L*′'s.

**Laws.** Up to a digest collision (about 2<sup>−128</sup> per pair), and with every tolerance 0
for the first:

1. *Nothing is lost:* (*W* ⊖ *L*) ⊕ *L* = *W*, with an empty report. Each leaf falls in the
   first case, since *l*′ = *l*; entities, components and orders are given back as they
   were recorded. With a tolerance, a leaf left out is within *t* of *W*'s.
2. *Nothing is made up:* *L* ⊖ *L* is empty, and the empty sheet over any *L*′ is *L*′.
3. *Each side keeps what it alone moved:* where *W* and *L* agree on a leaf, the result is
   *L*′'s; where *L*′ and *L* agree, it is *W*'s. A refused merge is the one exception:
   its component is *W*'s, whole.
4. *A disagreement is said once:* with *M* = (*W* ⊖ *L*) ⊕ *L*′, laying *M* ⊖ *L*′ over *L*′
   gives *M* with an empty report. This is the first law, applied to *M* and *L*′.

**Order.** Among a parent's children, those in the longest run that keeps the level's
order are not written. With *n* children of which *k* moved, a sheet holds at most *k*
places, found in O(*n* log *n*) and laid in O(*n*).

**Hierarchy.** Following parents from any entity of the result ends at a root, unless
*L*′ itself holds a loop. A loop that the merge closes has at least one edge the sheet
moved, since *L*′ has none; the first such entity in the level's order takes *L*′'s parent
back. Each step gives one edge back for good, so there are at most as many steps as moves,
and each costs at most the length of its loop.

## What a save keeps that a scene never does

A component says what it is through its **provenance**. Authored and
tool-authored components are a scene's content. Runtime components — what the
engine computes or keeps while running — are never written to a scene. A few of
them are needed to *resume* a game rather than restart it, and declare
themselves **resumable**:

A Rust component says so with `#[component(provenance = Runtime, resumable)]`:
an audio source's `PlaybackState`, so a loaded game resumes each sound where it
was and a sound that already played does not play again. The other resumable
kinds are declared while the engine runs: a behavior's state companion, `Guard#state`, registered `Runtime` and resumable
beside the `Guard` its script declares; and a [system](./scripting/behaviors-and-systems.md#a-system-at-a-glance)'s
component with its companion, `Regeneration` and `Regeneration#state`.

A save keeps every resumable component of every entity it holds. A behavior's
fields are merged like everything else — they live in its component, compared
field by field with the scene — so a field the game never changed takes the
author's edit made since, and a field the game changed keeps the game's value.
That is how a guard saved half-way through an attack loads half-way through it:
its [state companion](./scripting/saves-and-edits.md#saved-mid-sentence) carries its state, its
timers' remaining time, the machine stopped at its `await`, and the facts of its
life — whether it has spawned, whether it faulted and under which code.

A system's state lives on an entity no author made: the one the engine keeps
for each system while the game plays, named `system:Regeneration`. A scene never
holds it — whatever the encoding, the Play snapshot included — so pressing Stop
takes it away. A game save holds it as an entity the game made, under that
named id rather than a created number, with the system's fields and companion:
its timers, a sweep it stood part-way through, a fault. Loading finds the entity
of that name again instead of making a second; a save whose system the project
has since renamed or removed loads, and the engine gives the stale entity up
once play resumes.

## Lifecycle across a save

Because those facts are recorded, not guessed, each lifecycle member runs
exactly when its name says:

| Moment | `OnSpawn` | `OnLoad` |
|---|---|---|
| A scene starts playing — Play in the editor, a fresh level | runs, once per entity | — |
| A game save is restored | — the save remembers it already ran | runs, before anything else |
| An entity spawned during play | runs | — |
| Stop in the editor, then Play again | runs again — a fresh start, not a restore | — |

`OnLoad` is the place for what a script must rebuild after a restore — a
cached handle, a sound that should resume. A body the save caught part-way
waits behind it and resumes once `OnLoad` is done.

## Pressing Play is not saving a game

The editor's Play button does not take a game save. It takes a **snapshot** of
the scene — the fastest encoding there is, bound to the build that wrote it —
and Stop puts it back. A snapshot holds the scene, not a game: Stop throws
away what the game did, and the next Play starts fresh, with `OnSpawn`, never
`OnLoad`. See [the editor's play modes](../reference/editor.md#04--play-mode).

A game save, by contrast, never uses the snapshot encoding even when asked for
the fastest load: it holds state the engine wrote while running, which a
snapshot refuses, so it is written compactly instead.

## In code

```rust,ignore
// Save the running game against the scene it was started from.
let save = world.save_game(scene_id, &scene_file, SerializationGoal::SmallestFileSize)?;

// Later — even after the author patched the scene — load it back.
let report = world.load_game(&save, &scene_file)?;
for entry in &report.entries {
    log::info!("{entry}");
}
```

`SerializationService::save_base(&save)` reads which scene a save was taken
against, so a loader can find the right scene file before loading.

## Next steps

- [How-to: save and load scenes](../how-to/save-and-load-scenes.md) — scenes,
  game saves and stamps with the real API.
- [Serialization](./serialization.md) — records by name, persistent ids, the
  load report, encodings.
- [Stamps](./stamps.md) — the other kind of difference a file can hold.
- [Scripting](./scripting/index.md) — what a script's saved state is, and how a body
  resumes after an edit.
