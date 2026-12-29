# Zones

A game is rarely one level. The player leaves a wood for a cave, comes back an hour later,
and expects the tree they felled to be on the ground. A **zone** is a level opened in the
running world: it can be closed, which takes everything of it out, and opened again, which
finds it as it was left.

This page explains what belongs to a zone, what becomes of it once closed, and how the
player goes from one to the next. For what is written to a file, see
[Scenes and game saves](./saves.md).

---

## Leaving a level and coming back

Picture a theatre with several sets. When a scene ends, its set is rolled off the stage.
Nobody puts the chairs straight: a note says which were knocked over, and the set comes back
that way. The actors are not part of a set. They walk off one and onto the next.

<figure class="kp-steps">
<div class="kp-figure-frame">

{{#include ../images/persistence/zones.svg}}

</div>
<ol class="kp-steps-text">
<li><strong>Open.</strong> The wood's entities are in the world, and belong to the wood. The player belongs to the game.</li>
<li><strong>Close.</strong> Everything of the wood goes at once. Its differences from the level are kept on a sheet.</li>
<li><strong>Another one.</strong> The cave opens. The player its level holds is not brought: the game has one.</li>
<li><strong>Come back.</strong> The wood's level is read again, and its sheet laid over it.</li>
</ol>
</figure>

```rust,ignore
let ticket = world.open_zone(wood)?;   // its level's asset
// … on a later frame, `take_load_outcome(ticket)` says it is there

world.close_zone(ZoneId::of_level(wood));
world.open_zone(cave)?;
```

Several zones may be open at once: open the next before closing the last, and the player
crosses with no loading screen.

## Whose is it?

Every entity belongs to one zone, or to the game itself.

- What a level holds belongs to the zone opened from it.
- What is made while a zone is **active** belongs to that zone: an arrow shot in the wood
  leaves with the wood. The first zone opened is the active one, and when it closes, the one
  open the longest takes its place. `set_active_zone` chooses another, or the game.
- What a script makes belongs to the zone of the entity that made it.
- A child belongs to its parent's zone. `move_to_zone` moves an entity, and all beneath it.

One level may be opened twice under two names, `open_zone_as(ZoneId::named("cellar-2"), cellar)`:
each has entities of its own, and keeps a sheet of its own.

## Travellers

A **traveller** is an entity that goes from level to level: the player, a companion, a
horse. Put the `Traveller` component on it, with a name.

- As its level opens, it is let off: it belongs to the game from then on, with everything it
  carries. Hung from something in the level, it is taken off and stands where it stood.
- As a zone closes, a traveller in it stays, where it stands. A player on a zone's boat is
  still there once the boat is gone.
- **The game has one of each name.** An author may place a player in every level, to try each
  one alone: the first met is kept, and no level brings a second. One that died is not brought
  back either; bringing it back is the game's to decide.

A traveller without a name is known by its place in its level: two levels each bring their
own.

## What a closed zone keeps

A closed zone keeps a [sheet over its level](./saves.md#a-sheet-over-a-level): the values
that moved, what was made and what is gone. It keeps what a game save keeps, by the same
rules. So the author can edit a level while the player is elsewhere, and both are there on
return: the edit, and what the player did. The same goes for
[stamps](./stamps.md) and for scripts.

The sheet is written off the frame. Until it is, the zone is held whole, and opening it at
that moment puts it back exactly as it was, with nothing read. A value only the session holds,
such as a mesh made in code, survives that way alone: a sheet cannot hold it, and says so in
the log.

> [!NOTE]
> An entity of the zone that names one outside it, such as a guard aiming at the player, names
> nobody once the zone was left and comes back from its sheet.

## When something goes wrong

Nothing half-opened is ever in the world.

| What happens | What you get |
|---|---|
| The level is missing, damaged, or names an unknown component | The outcome says why; the world and the zone's sheet are as they were |
| The zone is open, or being opened | `ZoneRefused::AlreadyOpen`, at once |
| The name is kept for another level | `ZoneRefused::OtherLevel`: what was done there would be lost |
| `close_zone` on a zone being opened | The opening is withdrawn; a zone left stays as it was left |
| Two travellers of one name in one level | The first is brought, the second reported |
| The game is saved while it has a zone, open or left | Refused, and the former file stands: a save holds one level |
| A sheet cannot be written | The zone stays held in memory, whole; `ZoneStage::Closed { problem }` says why |

`zones()` lists each zone the game opened: its level, and whether it is `Opening`, `Open` or
`Closed`.

## With the rest of the engine

- **Loads.** An opening is a [scene load](./serialization.md#atomic-loading): read and checked
  off the frame, landed at a frame's boundary, in its turn among the loads filed.
- **Checkpoints.** Going [back to a checkpoint](./saves.md#checkpoints) puts the zones back
  too: which were open, which was active, what each closed one had kept, the travellers met.
- **Another scene.** Loading a scene or a saved game in the world's place forgets every zone. An
  opening asked behind it finds its level as the author made it.
- **Physics, sounds, scripts.** What leaves with a zone is forgotten by each as if destroyed,
  and met again as it opens. A script goes on from where it stood. Its `OnDespawn` does not run:
  leaving is not dying, and no enemy leaves its loot behind because the player walked away.

### The formal part

*This part is for readers who want the guarantees stated precisely.*

**Notation.** *L* is the level as it was when the zone *z* was opened, *L*′ the level now.
Each entity *e* of a level has an identity *i*(*e*); w(*a*, *b*) is the identity *b* has
within *a*, a digest of both. *T* is the set of travellers met by the game, *W*<sub>z</sub> the
entities of *z* in the world, and ⊖, ⊕ take and lay a sheet, as in
[Scenes and game saves](./saves.md#the-formal-part).

**Identities.** Let *t*(*e*) be the nearest traveller at or above *e* in its level, if any. In
the world *e* is known as

> κ<sub>z</sub>(*e*) = name(*e*) if *e* is a named traveller, w(κ<sub>z</sub>(*t*(*e*)), *i*(*e*)) if it
> hangs from one, and w(*z*, *i*(*e*)) otherwise.

A member of an [imprint](./stamps.md) takes w(κ<sub>z</sub>(root), ·) in place of the last two, its
root being the nearest one when stamps are nested. So,
up to a digest collision, two zones share no identity but those of travellers, and one level opened
under two names gives two disjoint sets.

**Opening.** With *S* the sheet kept (empty at first), the opening adds

> (*S* ⊕ *L*′∖*T*(*L*′)) ∪ { *e* ∈ *L*′ : *t*(*e*) exists, and no traveller at or above *e* is in *T* },

where *T*(*L*′) is all that is at or beneath a traveller of *L*′. Then *T* grows by those
brought, and by every traveller alive.

**Closing.** The travellers of *z* and all beneath them go to the game first. Then
*S* = *W*<sub>z</sub> ⊖ *L*∖*T*(*L*), against *L* and not *L*′: read again at the close, a level
edited meanwhile would make the author's edit look like the player's.

**Laws.**

1. *One of each.* At any time at most one entity is known by a given name. An opening brings a
   traveller only if it is not in *T*; it is checked again as it lands, on the frame, and
   prepared anew when *T* gained or lost one that matters, or when *S* is not the sheet it was
   laid with. The zone's own identities are fresh, as *z* is refused while it is open.
2. *Nothing is lost.* Closed and opened with *L*′ = *L*, a zone is *W*<sub>z</sub> again. This is
   the first law of sheets, since the sheet is taken and laid over the same *L*∖*T*(*L*). The exceptions are
   the values no sheet can hold.
3. *The author's edits arrive.* With *L*′ ≠ *L*, a leaf the player did not touch is *L*′'s. This
   is the third law of sheets.
4. *A traveller stands where it stood.* Let *P* be the world matrix of what it hangs from, and *M*
   its own. Taken off, its matrix is *PM*, split into a translation, a rotation and a scale. The split is exact
   when *PM* has no shear, which only a turned child under a parent stretched unevenly can give.

**Cost.** On the frame, a close costs the pages the zone owns by pointer, and a copy of its rows in
the pages it shares; writing the sheet is off the frame and linear in the zone. A checkpoint copies
no sheet: it shares each, written or not.

## Next steps

- [Scenes and game saves](./saves.md) — what a sheet records, and how it is laid.
- [Data and the ECS](./ecs.md#pages) — how a zone's rows are kept together, so a close is quick.
- [How-to: save and load scenes](../how-to/save-and-load-scenes.md#go-from-level-to-level) — the
  steps, in code.
