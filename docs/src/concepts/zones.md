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

An entity may be carried from its zone to another, or to the game. The author's edits still
[reach it](./saves.md#what-left-its-level): as the zone it is in opens again, or as the game is loaded.

The sheet is written off the frame. Until it is, the zone is held whole, and opening it at
that moment puts it back exactly as it was, with nothing read. A value only the session holds,
such as a mesh made in code, survives that way alone: a sheet cannot hold it, and says so in
the log.

## Who names whom

The player carries a key, and the key names a door of the cellar. What does the key open once
the cellar is closed? Nothing, for now. Think of a coat check: the coat is out of sight, but
its ticket is given to no one else, and the coat comes back under that ticket.

<figure class="kp-steps">
<div class="kp-figure-frame">

{{#include ../images/persistence/sleeping.svg}}

</div>
<ol class="kp-steps-text">
<li><strong>A name.</strong> The key holds the number of the door.</li>
<li><strong>Asleep.</strong> The cellar is closed. The door is not in the world, and its number is kept.</li>
<li><strong>Reserved.</strong> Whatever is made meanwhile takes another number.</li>
<li><strong>Awake.</strong> The cellar is back, the door has the number it had, the key opens it.</li>
</ol>
</figure>

An entity of a zone left is **asleep**: `contains` says it is not in the world, and
`is_asleep` tells it from one destroyed. As its zone opens again it has the id it had, so every
value that names it is right without being touched, wherever it is: a component, a script's field,
a local of a script stopped at an `await`.

It works both ways. The guard of a closed zone that aimed at the player aims at them again. So
does the lever of one zone that names a gate in another, whichever opens first.

| Whom a value names | What it reads |
|---|---|
| An entity asleep | Nobody, until its zone opens |
| One destroyed, while its zone was open or since | Nobody |
| One its author took out of the level meanwhile | Nobody |
| One made in the zone, in play | That one, once the zone opens: it is on the sheet |

Never another entity: an id is not given again while something names it, and a scene added
twice leaves the sleepers of the first their identities. A companion renamed since, or who
travels no more, is found all the same.

If a [stamp](./stamps.md) is edited while part of one of its copies is asleep, that part comes back
as it was left. The report of the edit says so.

> [!WARNING]
> The engine reads the components to know which ids are named. A list of your own, outside the
> world, is not seen: an id only it holds may name nobody once its zone is back. Keep such a list
> in a component.

## When something goes wrong

Nothing half-opened is ever in the world.

| What happens | What you get |
|---|---|
| The level is missing, damaged, or names an unknown component | The outcome says why; the world and the zone's sheet are as they were |
| The level holds a stamp that cannot be read | The outcome names it. The game may [open the zone without it](./saves.md#when-a-mod-is-gone): `go_without` |
| The zone is open, or being opened | `ZoneRefused::AlreadyOpen`, at once |
| The name is kept for another level | `ZoneRefused::OtherLevel`: what was done there would be lost |
| `close_zone` on a zone being opened | The opening is withdrawn; a zone left stays as it was left |
| A zone opens, and the level one of its entities came from cannot be read | It opens; that entity is as it was left, and the report says so |
| Two travellers of one name in one level | The first is brought, the second reported |
| A game is saved, and the sheet of a zone cannot be written | The save names the zone, and the former file stands |
| A game is loaded, and the level of a zone open in it cannot be read | The outcome names the level; the world and its zones are as they were. Loaded without it, the game has that zone left, its travellers let off |
| A sheet cannot be written | The zone stays held in memory, whole; `ZoneStage::Closed { problem }` says why |

`zones()` lists each zone the game opened: its level, and whether it is `Opening`, `Open` or
`Closed`.

## With the rest of the engine

- **Loads.** An opening is a [scene load](./serialization.md#atomic-loading): read and checked
  off the frame, landed at a frame's boundary, in its turn among the loads filed.
- **Checkpoints.** Going [back to a checkpoint](./saves.md#checkpoints) puts the zones back
  too: which were open, which was active, what each closed one had kept, the travellers met, and
  who was asleep.
- **Saves.** A [game save](./saves.md#a-game-of-several-places) holds every zone, open or left,
  and loading it puts them back in the place of those there.
- **Another scene.** Loading a scene in the world's place forgets every zone. An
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

*S* also draws what came to *z* from another level. Those are first [caught up](./saves.md#the-formal-part) with their own level as it is
today; and what left *z* for elsewhere is not brought by *L*′, whatever its author did of it since.

**Closing.** The travellers of *z* and all beneath them go to the game first. Then
*S* = *W*<sub>z</sub> ⊖ *L*∖*T*(*L*), against *L* and not *L*′: read again at the close, a level
edited meanwhile would make the author's edit look like the player's.

**Names.** A world gives each entity *e* an id ι(*e*), its number and how many times that number
served. Let *A* be the entities alive and *Z* those asleep. A close moves *W*<sub>z</sub> from *A* to
*Z*; an opening that brings an entity known as κ, held in *Z* for the zone *z*, brings it under that
entity's id. On a sheet, a value that names an entity of *z* holds its identity *i*, one that names
another holds its κ. For a traveller that is its name, which may change; so the sheet notes who
bore it, and looks for that one first. The **directory** *D* is the map between ids
and κ over *A* ∪ *Z*, taken on the frame and read off it.

*Invariant:* ι is injective over *A* ∪ *Z*. New ids come from the numbers of neither, so a value
holding ι(*e*) means *e* or no one.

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

5. *A name survives.* If *v* names *e* when the zone of *v*, of *e*, or both are closed, then
   once both are open *v* names *e*, or no one if *e* was destroyed or left its level. *Proof.* If
   only the zone of *e* closed, *v* was not written: it holds ι(*e*), which the invariant keeps for
   *e*. If that of *v* closed, *v* was written as κ(*e*) and is read through *D*. κ names one entity
   of *A* ∪ *Z*, and as the opening lands each name read is checked against the world of that frame:
   a difference has it prepared anew. So *v* is ι(*e*) again, and the first case ends the proof. ∎

**Giving ids back.** A zone visited once would hold its ids for good. When more entities are asleep
than alive, a search reads a photo of the world and every sheet off the frame, and marks the
sleepers a value names; the others' ids are free from the next boundary on. It is run once
|*Z*| > max(4096, |*A*|, 2*r*), *r* being how many the last one left.

*It takes no id in use.* A value gets a name from another value or from an entity alive. An id
named by none when the photo was taken, its entity asleep, can be named by none later, unless its
zone opened, or the world went back, and either discards the search. ∎

*Bound.* Let *N* be the sleepers something names. A search leaves *r* ≤ *N*, so between two the
ids asleep stay under max(4096, |*A*|, 2*N*), but for what is closed while one runs. The work is
paid for: a search needs at least as many new sleepers as the last one left.

An id named from inside its own zone alone counts as unnamed. The sheet holds the identity there,
not the id, so the pair comes back under new ids and still agrees.

**Cost.** On the frame, a close costs the pages the zone owns by pointer, and a copy of its rows in
the pages it shares; writing the sheet is off the frame and linear in the zone. A checkpoint copies
no sheet: it shares each, written or not. The directory costs a few pointers: it shares the
identities by parts, and giving one entity its identity afterwards copies one part of each side,
not the whole. With 10,000 entities closed and opened among 100,000, that is about 40 µs.

## Next steps

- [Scenes and game saves](./saves.md) — what a sheet records, and how it is laid.
- [Data and the ECS](./ecs.md#pages) — how a zone's rows are kept together, so a close is quick.
- [How-to: save and load scenes](../how-to/save-and-load-scenes.md#go-from-level-to-level) — the
  steps, in code.
