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
| Runtime state | never | what the engine needs to resume — a script's fields, a crate in mid-air |
| Loaded with | `load_world` / `replace_world` | `load_game(save, level, scene)` |

The first consequence is size: a save in a level where the player moved three
things holds three values. On a level of 10 000 entities whose scene file is 1 MB, a
save weighs about 100 bytes when nothing moved, 4 KB when a hundred things did. The second is the one that matters — a save made
before the author's last patch still loads into the patched scene, and gets the
patch.

## What a save holds

Picture the level as a drawing, and what the player did as a transparent **sheet** laid
over it. The sheet holds only the player's strokes. Change the drawing underneath, lay
the same sheet back, and the strokes are still where the player drew them, over the new
drawing.

A save, a `SaveRecord`, is that sheet and the name of its drawing:

| Field | What it records |
|---|---|
| `level` | the scene the save was taken against, by asset id |
| `sheet` | [how the world differs from it](#a-sheet-over-a-level): the values that moved, the entities made and gone, the components put on and taken off, the children that changed places |
| `imprints` | the [imprints](./stamps.md) the game made, each as a link to its stamp and a sheet of its own |
| `outlines` | what a game [without the stamp](#when-a-mod-is-gone) of one of them must know of it: its parts that something else hangs from, and the name it travels under |

A game that goes from level to level holds [several places](#a-game-of-several-places): its
file has one such sheet for each.

Taking a save compares the running world with the level value by value. What is equal is
not written: that is why it stays small, and why a later edit of the level reaches it.

A value only the session holds, such as a mesh made in code, cannot be written. When it
stood over one the level has, the level's own comes back at the load; the save says
`NotSaved` for it.

## A game of several places

A game may have one level open, three it left, and a player who belongs to none. All of it is
in one file.

Picture a folder with one sheet per place, and a list on its cover: which places are open,
which were left, and which thing in one is spoken of in another.

<figure class="kp-steps">
<div class="kp-figure-frame">

{{#include ../images/persistence/game-file.svg}}

</div>
<ol class="kp-steps-text">
<li><strong>Before.</strong> The cave is open, the wood was left. The player's key opens a chest of the wood, which is asleep.</li>
<li><strong>Save.</strong> The cave's sheet is taken from the photo, as if the cave closed. The wood's sheet is copied as it is.</li>
<li><strong>Load.</strong> The cave's level is read as it is today, its sheet laid over it. The wood's level is not read.</li>
<li><strong>After.</strong> The same places open and left, the same one active; the chest is asleep, and the key names it.</li>
</ol>
</figure>

What comes back with a game:

- **Each [zone](./zones.md)**, open or left, in the order they were opened, and the active one.
- **The travellers met**, the dead ones too: no level brings back a player who died.
- **Who is where.** A player saved at the wheel of a zone's boat is at the wheel.
- **Every reference**, from any place to any other. What a zone left holds and something
  names keeps a number, asleep; the rest gets one the day the zone opens.

The game itself may have a level, or none when all of it is in zones.

A zone being opened as the game is saved is not in the file: it was not there yet. If it was
left before, it is saved as it was left.

What the author changes of someone who is no longer where they were placed [reaches them
too](#what-left-its-level).

A traveller the author adds to a level that is open in the save comes the next time that level
opens, not with the save.

Loading is one load, and all or nothing. If the level of an open zone cannot be read, the
outcome names it, and the world, its zones and its checkpoints are as they were. A place left
is not looked at: a level missing there says so the day it is opened. An opening asked while
the game loads is done in the loaded game, unless that game has the zone open already, or
keeps it for another level.

## What a game keeps outside its world

Not everything a game remembers is somewhere in the level. The quests done, the time played,
what was unlocked: no entity holds them. They are the game's own **sections**.

Picture the logbook of a ship. It is not a part of the ship, but it is carried aboard, and
when the voyage goes on after a stop, both are needed.

```rust,ignore
#[derive(Clone, Default, Serialize, Deserialize)]
struct QuestLog { done: Vec<String> }
register_save_section!(QuestLog, "quest_log");
```

That is all. The runtime then holds the log as `Arc<RwLock<QuestLog>>`, which the game reads
and writes, and it goes where the world goes:

- **A save holds it** as it was the moment the save was asked for, like the photo.
- **A load puts it back** as the game lands, together with the world. One that cannot be read
  refuses the load by name, and nothing has changed.
- **A checkpoint keeps it**, and going back goes back for it too.

A section is written by the names of its fields: with `#[serde(default)]`, a field added since
takes its default. A section the save lacks altogether takes its own default. One that no code
registers today, because a mod was taken off, is not lost: it is kept as it was written, and
goes into the next saves until the code that reads it is back.

Opening another level leaves the sections alone: they are the game's, not the level's. A new
game starts them over with `GameWorld::reset_sections`.

**It holds plain values.** The handle of an entity or of an asset means nothing in another
run, so the engine refuses at boot a section that could hold one, and names it. Name an entity
by its `PersistentId`, an asset by its uuid. An option inside another is refused too: the file
writes "nothing" and "something that is nothing" the same way. Use an enum.

## Saving while the game runs

An autosave that freezes the picture for a tenth of a second is one players notice. So a
running game does not write its save on a frame: it **files** it, and keeps playing.

Picture a photographer at a chess game. Nobody has to hold their hand in the air while
the moves are written down: one photo is taken, the players go on, and the notes are made
from the photo.

`file_save_game` takes that photo of the world, and returns a **ticket**. The `loading`
family makes the file off the frame, within the time the DCC lends it. The file holds the
moment you asked for, whatever happened since.

### A photo of the world

Copying a whole level would take longer than a frame can spare. The photo copies
nothing: it shares what the world already holds, until the game writes over it.

<figure class="kp-steps">
<div class="kp-figure-frame">

{{#include ../images/persistence/world-photo.svg}}

</div>
<ol class="kp-steps-text">
<li><strong>The photo is taken.</strong> The world stores each kind of component in columns. The photo points at the very same columns: not one value is copied.</li>
<li><strong>The game writes.</strong> An entity moves. The column of places is shared, so the world copies that column alone and writes its own; the photo keeps the former.</li>
<li><strong>The save is made elsewhere.</strong> Off the frame, the photo is compared with the level and the file is written.</li>
<li><strong>The photo is let go.</strong> The former places go with it, and the other columns are the world's alone again.</li>
</ol>
</figure>

What a save costs while it is being made is the memory of what the game writes meanwhile:
nothing for a column nobody touches, one more copy of the places when everything moves.

The photo is a `WorldPhoto` (`World::photo`), and it reads as a `&World`, on any thread:
whoever can read a world can read it. Nothing can write to it.

### What becomes of a filed save

- **One file, one waiting save.** Asking twice for the same file before the first is
  started writes the second alone; the first ticket answers `Replaced`. Two files never
  replace each other.
- **In order.** Saves are written one at a time, in the order they were filed, so a file
  never goes back in time.
- **Whole or not at all.** The new file takes the former one's place once it is complete, and
  the former one [is kept](#the-former-save). A full disk, a read-only file or a crash leaves
  what was there, and the ticket answers why.
- **The stamps too.** The imprints are written against their stamps as they were at that
  moment, even if a stamp's file changes before the save is made.
- **Quitting is safe.** A save filed on the last frame, or from the app's `on_shutdown`,
  is written before the engine stops.
- **Eight files at most wait at once**; one more is refused at once, and its ticket says so.
- **Every place.** The [zones](#a-game-of-several-places) are those of that moment too. If the
  sheet of one cannot be written, the save fails and names it.

## The former save

A disk can spoil a file that was written well. So a save does not erase the one it replaces:
that one stays beside it, `slot_1.ksave.previous`, until the next.

<figure class="kp-steps">
<div class="kp-figure-frame">

{{#include ../images/persistence/former-save.svg}}

</div>
<ol class="kp-steps-text">
<li><strong>Two saves stand.</strong> The slot holds the last game, and the one it replaced is beside it.</li>
<li><strong>A second name.</strong> The file in the slot is given another name. It is one file still: nothing is copied.</li>
<li><strong>The new one.</strong> Written whole apart, it takes the slot in one move.</li>
<li><strong>The former one is kept.</strong> The second name becomes that of the former save.</li>
</ol>
</figure>

`read_save` reads the file and checks each of its parts against the digest written with it. When
it does not read, the error says why, and where the former save is **if that one reads**. The
game then asks the player: go back to the save before, or not. The engine never chooses alone,
since the former one is an earlier moment.

Where a disk cannot give a file two names, the former one is copied. If it cannot be kept at
all, the new save is written all the same and the log says so: the player's last hour matters
more than the one before.

A save too large to be read back, over 256 MiB, is refused as it is written: it would take the
place of one that reads.

## Checkpoints

The player walks into a boss room, loses, and starts again at the door. Loading a file
for that takes a moment, and writing one just before the door takes another. A
**checkpoint** does neither: a photo stays in memory, and the world goes back to it.

Picture a sheet of tracing paper laid over a drawing. You draw on it. Wipe the sheet, and
the drawing is as it was, ready for another try. Or press it down, and your strokes are
part of the drawing.

<figure class="kp-steps">
<div class="kp-figure-frame">

{{#include ../images/persistence/checkpoint.svg}}

</div>
<ol class="kp-steps-text">
<li><strong>Lay.</strong> The game takes a photo of the world. Nothing is copied.</li>
<li><strong>Play.</strong> The world writes on columns of its own; the photo keeps the former ones.</li>
<li><strong>Go back.</strong> Every value, entity and id is again what it was. What was made since is gone. The checkpoint stays.</li>
<li><strong>Or keep.</strong> The world stays as it was played, and the checkpoint is forgotten.</li>
</ol>
</figure>

```rust,ignore
world.lay_checkpoint()?;          // at the door
world.return_to_checkpoint();     // the player lost: the door again
world.keep_checkpoint();          // the player won: no way back
```

Checkpoints stack. Going back and keeping are always about the last one laid; keep it, and
the one below is next. Eight at most are laid at once, and one more is refused; an app that
wants another number provides a `CheckpointConfig`.

### What goes back with the world

The world is not alone in remembering things. Going back reaches the rest too:

- **Bodies** are made again where the photo left them, with the speed they had, asleep if
  they were asleep. Two that touch hear `Touched` again, as after a load.
- **Scripts** go on from their state: their fields, their timers, the `await` they stood
  at. `OnLoad` runs, `OnDespawn` does not. What was sent since is never heard.
- **Sounds** go on from where they were.
- **Assets** the photo names stay in memory, even when the world names them no more.
- **Zones** are again open or closed, each with what it [had kept](./zones.md).
- **Sections**, [what the game keeps outside its world](#what-a-game-keeps-outside-its-world),
  are what they were.
- **Imprints** are again on the stamp they were laid from, then follow the stamp's file if
  it was edited since.

What a developer changed since stays changed: a script edited after the checkpoint keeps
its new fields, and the values the photo holds are read under them.

### When it happens

`return_to_checkpoint` is done at the start of the next frame, and `is_returning` says
whether it is still to come. Scene loads keep their turn: one filed before the return lands
first, and is undone with the rest; one filed after it lands after it. A load that was
still under way when the checkpoint was laid is part of that moment, so it lands again.

A checkpoint lives as long as the game runs. To find it again tomorrow, write a save.

## Loading a save: a three-way merge

Loading takes the scene **as it is now**, and the save. For every value the save holds,
it knows three things: what the level held when the save was taken, what the game made of
it, and what the level holds today.

<div class="kp-figure-frame">

{{#include ../images/persistence/three-way-merge.svg}}

</div>

- a value the **game changed** loads as the game left it — even if the author
  changed it too, unless [its rule](#a-sheet-over-a-level) says to add them up: the
  player's game is what the save is for;
- a value the **game left alone** follows the scene as it is now, so the
  author's later edit reaches every save;
- an entity the game **made** is added; one it **destroyed** stays gone, with what hung
  from it; a component it **removed** stays removed;
- an imprint the game made, by [spawning a stamp](./scripting/writing.md#an-entity-named-before-it-exists),
  is laid from the stamp **as it is now**, with what play changed on it: correct the stamp,
  and the copies in every save are corrected.

What the two sides disagree on is said in the load's report, never settled in silence:

| Report | When |
|---|---|
| `BothChanged` | the game and the author changed the same value: the game's was kept, or the two combined by the value's rule |
| `MergeRefused` | the two changes cannot hold together |
| `RemovedFromScene` | the game changed an entity the scene no longer has: the scene's removal wins |
| `DeadReference` | a value names an entity neither side holds: it loads as a reference to nowhere |

A save is laid over the level it was taken against and no other: `load_game` takes the
level's id beside its file, and refuses a save of another level (`OtherLevel`).

The whole load is [atomic](./serialization.md#atomic-loading): if anything
cannot be read, a stamp that an imprint of the save links to included, the world is
exactly as it was before the call. The player may choose to
[go on without it](#when-a-mod-is-gone).

### What left its level

The player comes from the first level and is in the third. A crate of the wood was carried to
the town. The author opens the wood, and corrects them both. Where should the correction go?
To them, wherever they are.

For that, the game keeps each one that left as its level had it, the way one keeps the
photo of a thing lent. The three versions the merge needs are then there: as it was, as the
player left it, as the level has it today.

<figure class="kp-steps">
<div class="kp-figure-frame">

{{#include ../images/persistence/away.svg}}

</div>
<ol class="kp-steps-text">
<li><strong>Placed.</strong> The author puts a brown crate in the wood.</li>
<li><strong>Carried.</strong> The player takes it to the town. The game keeps the crate as the wood had it.</li>
<li><strong>Edited.</strong> The author paints it red, in the wood's level.</li>
<li><strong>Loaded.</strong> It is red, and in the town: the author's colour, the player's place.</li>
</ol>
</figure>

The rules are those of any entity of a level, and a few follow from the distance:

- What the author hangs from someone who left comes with them: a map put in the player's bag
  is there at the next load, once. What the player threw out of the bag does not come back.
  One that was in the level already goes with them too, unless the player hung it elsewhere or
  destroyed it: then it stays as the player left it. If the place they went to is closed, it
  waits for them, and whatever named it still does.
- An author's move never ties a knot with one of the player's. The author hangs a lid from a
  crate; the player had put that crate on a chest, and the chest on the lid: the lid stays
  where it was, and the report says `MergeRefused`.
- One the author takes out of its level stays where the player has it. It left: it is not
  the level's to remove.
- A place left is caught up as it opens, a place open as the game loads. Only the levels its
  guests came from are read. If one cannot be, the guest stays as the player left it, the report
  says `NotLoaded`, and the next load tries again.
- One that is back in its own level is an entity of that level again, if the level still has
  it, and one destroyed is forgotten.
- A part the player took off an imprint follows its stamp from then on by itself, wherever the
  rest of the imprint is.

**A save outlives the code that wrote it.** A sheet holds a piece of a component, such as
the `range` of a light, and no type reads a piece alone. So the load puts each piece into
the level's own component, reads the whole through today's type, and takes the piece out
again. A field, a variant or a component renamed since (`formerly`) is followed; a field
that is gone is reported `Dropped`, and the level's value stays.

## When a mod is gone

A player goes on with a game, and a mod they had is no longer installed. The save holds a
sword that mod brings, and a town it adds. What should happen?

First, nothing. The load is refused, and says all that is missing at once, so the player can
put it back. Or they choose to go on without it. Then the rest of the game loads, and what
depended on the mod sleeps: it is kept, and comes back with the mod.

<figure class="kp-steps">
<div class="kp-figure-frame">

{{#include ../images/persistence/missing-mod.svg}}

</div>
<ol class="kp-steps-text">
<li><strong>With the mod.</strong> The sword is a link to the mod, and what the player did to it.</li>
<li><strong>Without it.</strong> The sword is dormant: in the bag, bare, keeping what the save said.</li>
<li><strong>Saved again.</strong> What it kept is written back, word for word.</li>
<li><strong>The mod is back.</strong> The sword is whole.</li>
</ol>
</figure>

What sleeps, and how, depends on what is missing:

| What is missing | What becomes of it |
|---|---|
| The stamp of something made in play: the sword | It stays in the world, **dormant**: its parent and a `Dormant` component, nothing else, but the `Traveller` of one that travels |
| The stamp of something a level holds: a lamp in the wood | It is not in the level. One dormant entity of the place, its **keeper**, holds what the player had done to it |
| The level of a zone that was open: the town | The zone is left, as if the player had closed it. They are let off, with all they carry, and stand among the roots of the game |

A dormant entity is an entity. It goes where its bearer goes, dies with it, and a
[checkpoint](#checkpoints) brings it back. Whoever names it still does. A game can find it by its
component, whose `needs` says which stamps it waits for, and show it as it likes: an empty slot
in the bag, a line that says "missing content".

What hangs from something missing sleeps too, for it has nowhere to be: the ribbon tied to the
sword's hilt. Meanwhile it hangs from the sword itself, and goes where the sword goes. So does a stamp of the game itself that holds one of the mod's: an imprint is there
whole, or it sleeps.

**The file never says that a mod was gone.** As the game is saved, each dormant entity is replaced
by what it kept, under its parent of the moment. A save made without the mod is thus an
ordinary save. It needs the mod, says so if it is not there, and is whole if it is.

A few things follow:

- "Missing" is anything that cannot be had: no file, a damaged one, a stamp that holds nothing or
  holds itself. All of them are named, those that a stamp holds included.
- A place left whose level or lamp is missing is not opened before the player accepts that too.
  What a load went without, the places opened after it go without.
- A name towards someone missing is kept: the crate that aims at the mod's lamp aims at it again
  once it is back.
- Putting the mod back while the game runs wakes no one. A zone opened from then on is whole; the
  rest is at the next load.
- The game's own level is never gone without: there would be no game.
- Where the player changed the order of children without the mod, theirs is kept, and what was
  missing goes back where its level or its stamp has it.
- A part the player took off an imprint is whole in the save, so it is there without the mod.
- A lamp the level holds and the player hung on someone does not follow them while its mod is
  gone: once it is back, the lamp stands where its level has it.
- A dormant entity destroyed is destroyed. A game that destroys a keeper loses what the player had
  done to what is missing there.

## What a studio says of old saves

The player's value always wins over the level's. Most of the time that is what everyone
wants. But a studio sometimes ships a patch that must reach the games already saved: a chest
nobody could lift, a boss that lives in another level now, a new field that should not start
at zero.

Picture a note pinned to the level: "for those who were here before, forget what you wrote on
the chest". Each saved game reads the note once, does what it says, and ticks it off.

<figure class="kp-steps">
<div class="kp-figure-frame">

{{#include ../images/persistence/directives.svg}}

</div>
<ol class="kp-steps-text">
<li><strong>Played.</strong> The player makes the chest weigh 180. The save holds it.</li>
<li><strong>Patched.</strong> The level says 40 now, and the studio's file says to forget the player's weight.</li>
<li><strong>Loaded.</strong> The save forgets it, and notes the name of what it did. The chest weighs 40.</li>
<li><strong>Played again.</strong> What the player does from then on is theirs, for good.</li>
</ol>
</figure>

The notes are in `saves.ron`, at the root of the project, beside `project.json`. Each is a
**directive**, with a name nobody else has:

```ron
[
    Forget(name: "chest is lighter", level: "scenes/cave.kscene", entity: 0x1f3a, component: "RigidBody", path: "mass"),
    Moved(name: "the boss goes to the tower", entity: 0x77, from: "scenes/cave.kscene", to: "scenes/tower.kscene"),
    Default(name: "armour starts at 50", component: "Health", path: "armour", value: 50),
]
```

| Directive | What it does to a save |
|---|---|
| `Forget` | What the player made of this value goes: the level's own stands. Without a `path`, all of the component, put on or taken off by the player included. If the player carried the entity to another level, it is given back there too |
| `Moved` | What the save says of the entity is said of the one the new level holds: its wounds, its death, the parts of its stamp, what the player hung from it. Whatever named it names it still |
| `Default` | Every component a save holds whole, and that was written before this field existed, starts with this value in it |

A level is named by its path under `assets/`, or by its uuid. An entity is named by its id in the
level's file; a `Forget` also takes the id a load's report gives. A path is written as a report
writes it: `light_type.Point.range`.

A few things follow:

- They are done in the order of the file, before anything of the save is laid, on every place of
  the game: a zone left years ago is ready when it opens.
- **Once.** The save keeps the names of those done, or that had nothing to do. A game started
  with the patch has them all noted: it was never in need of them. So never use a name again for
  another directive, and keep the lines of former patches: some player has not loaded since.
- **All of it or nothing.** One that cannot be done changes nothing, the report says why
  (`DirectiveUnmet`), and the next load tries again. A name no component or field has is one, so a
  slip of the pen shows. `Moved` is so when the new level does not hold
  the entity or the former one still does, when the player already met it in the new one, or
  when several zones were opened from one of the two levels.
- **Two moves in a row.** The boss goes to the tower in one patch, to the keep in the next: keep both
  lines. A save older than both goes through the tower to the keep, even once the tower is no more, and
  a `Forget` written between the two applies on the way. If the second move cannot be done, neither is.
- **A tie does not cross two levels.** The player had hung a lamp of the cave on the boss, and the boss
  goes: the lamp is again where the cave has it, and the report says so.
- Each value changed is an entry of the report, `Directed`, with the directive's name.
- **A player never loses a save to a mistake in the file.** If it cannot be read, the game loads
  without it, and says so. Build Game refuses to ship such a file.
- A shipped game has the file [sealed in its pack](./trust.md#signed-packs).

A field renamed needs none of this: [`formerly`](./serialization.md) follows it.

## Old saves tried before shipping

How does a studio know that a patch breaks nobody's game? It tries. Keep a few saves written by
the versions players have, and have the new game open them before anyone else does.

<figure class="kp-steps">
<div class="kp-figure-frame">

{{#include ../images/persistence/old-saves-tried.svg}}

</div>
<ol class="kp-steps-text">
<li><strong>Kept.</strong> Two saves of former versions sit in the project, in <code>saves/</code>.</li>
<li><strong>Tried.</strong> Build Game has the game it just built open the first. It loads, one sword lost.</li>
<li><strong>Refused.</strong> The second was made in a tower the patch has no more.</li>
<li><strong>Stopped.</strong> The build fails, and the former one stays. The studio mends, and builds again.</li>
</ol>
</figure>

Put them in `<project>/saves/`, as `.ksave` files. Each time, [Build Game](../reference/editor.md#09--build-game)
starts the built game once per save; with no save there, nothing is started. The game itself does it, not the
editor: it alone has the project's Rust components, its [sections](#what-a-game-keeps-outside-its-world) and its
compiled scripts.

For each save, it loads the game as it is, `saves.ron` included, then opens every zone the game had left. It says:

| Said | What it covers | The build |
|---|---|---|
| refused | the save does not read, its level or a stamp is gone, a zone left does not open | stops |
| lost | a value with no place to go, what was done to an entity the level has no more, a name that names nobody | goes on, with a warning |
| in conflict | a value the player and the patch both changed, two changes that cannot hold together | goes on, with a warning |
| to check | a directive that could not be applied, a value the engine cannot use | goes on, with a warning |

What costs the player nothing is not said: a new field at its default, a field renamed, a change a directive asked for.
Many entities in the same trouble make one line, with their number.

A game that crashes on a save, or is still at it after two minutes, refuses it. Each save has a game of its own, so the
others are tried all the same, whatever becomes of one.

To ship all the same, take the save out of `saves/`, or write `"allow_refused_saves": true` in `project.json`: the
build then goes on, and still says what was refused.

**How it is asked.** The game is started with the variable `KHORA_TRY_SAVE` naming the save. `run_winit` looks at it
before anything else, so a game with a `main` of its own answers too. No window opens, `setup` does not run and no frame
is played: the engine opens the pack, compiles its scripts, calls `EngineApp::provide`, where a game gives its sections,
and loads. A section that only `setup` or the bootstrap closure installs is at its default there. The answer is one line
of the standard output (`khora_sdk::saves_tried::TriedSave`), so a build machine can read it as the editor does.

The games run in a copy of the build, thrown away after. What one writes beside itself, a log or its settings, is not shipped.

## A sheet over a level

`Sheet` (`khora_data::scene::sheet`) is the sheet as a value: records in, records out, no
world and no file. `Sheet::between(level, world)` takes one, `sheet.over(level)` lays it
over the level as it is now and returns what the two disagreed on. A game save is a sheet
over its level, and an imprint in a scene is a sheet over its stamp: one difference, one
merge, for both.

A sheet holds:

| Part | What it records |
|---|---|
| `traits` | the values that differ, one column per component and value: `Transform`, `translation` |
| `drawn` | the entities the player's game made, whole |
| `added`, `removed` | the components it put on, or took off, the level's entities |
| `erased` | the level's entities that are gone; what hangs from one goes with it |
| `orders` | the children that moved among their siblings, each with the sibling it follows, and the one it comes before for when the first is gone |
| `witnesses` | the components that have a check, whole, for a merge that check refuses |
| `declared` | what the components a script declares look like, for those `traits` or `redeclared` names |
| `redeclared` | which of those a script changed after the level was saved, each with a digest of the level's declaration |

**One value at a time.** A sheet looks into a struct, and into an enum that kept its
variant, down to values it treats as one: a number, a text, a list, an option, a vector,
a rotation. Two rotations are never mixed axis by axis: the mix would be no rotation.
Mark a field `#[component(whole)]` to have the sheet treat it as one value too. A list is
written as one value, and [merged by its elements](#a-list-both-changed).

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

In Ergon, `[Merge(Relative)]` and `[Merge(Highest)]` on a field
[say the same](../reference/ergon.md#field-attributes): without one, a script's gold keeps
the player's amount and loses what the patch gave.

**A mix nobody made.** Two changes can each be right and be wrong together: a camera's
near plane from the player, past the far plane from the author. When a component's check
refuses the merged value for a reason neither side had, the player's whole component
comes back, and the report says `MergeRefused`. In the same way, two moves that would
hang two entities from each other are not both kept: the level's parent stands.

**A script that changed.** A game can run with newer scripts than its level was saved
with: `Guard` gained a `mana` field, and the level's file does not know it. The sheet
notes it. At the load, a level that still declares `Guard` as it did has not been saved
since, so it is read as the game had read it, and the player's `mana` comes back. A
level saved again since is right about its own fields: a value whose field it no longer
has is left out, and reported `Dropped`.

**Several versions at once.** A game can hold a level, a stamp and a copy of another
stamp, each saved under its own version of `Guard`. None of them decides for the others:
each value is kept under its field's name, with its own type, and the scripts running
when the game loads read them all, as they read any older file.

**A nudge is no change.** A settling body moves by less than anyone sees. A field's
`tolerance` says how much is nothing: a tenth of a millimetre for `Transform`. It is
measured from the level, so a slow drift is written once it passes it.

### A list both changed

Picture two people who each got a copy of one shopping list. Each crosses out and adds, and
then a third person writes the one list both meant: what either crossed out is gone, what
either added is there. Nobody compares line 2 with line 2: they read what is written.

A list in a save is merged the same way, from three versions of it: the level's when the
game was saved, the player's, and the level's today.

<figure class="kp-steps">
<div class="kp-figure-frame">

{{#include ../images/persistence/list-merge.svg}}

</div>
<ol class="kp-steps-text">
<li><strong>Before.</strong> The level gives a sword and a potion.</li>
<li><strong>Both change it.</strong> The player drinks the potion and finds a bow. The patch adds a shield.</li>
<li><strong>Who is who.</strong> Each element is found again in the level's former list. The sword is in all three; the bow and the shield are new.</li>
<li><strong>The merge.</strong> The sword stays, the potion is gone, the shield and the bow are both there.</li>
</ol>
</figure>

**Who is who.** An element is the one it was when the two are equal, or have the same
*name*: the first text, asset or entity it holds, in the order of its fields, those of an
enum's variant included. So a
`{ name: "sword", wear: 3 }` is still the sword once its wear is 5. Numbers and vectors have
no name: when as many stand between two elements found again, they go by their place, so the
third slot of an ammunition list stays the third slot. Two slots that swap their numbers read
as two elements moved.

| To one element | The result |
|---|---|
| one side changed it | its change |
| both changed it | field by field; the same field, by its type's rule, else the player's, and `BothChanged` |
| one side took it out, the other left it alone | it is gone |
| one side took it out, the other changed it | the player's choice, and `BothChanged` |
| either added it | it is there |

The order is the level's of today. What the player added or moved goes after the element it
follows in the player's list; where both added at one place, the level's come first.

It holds for an array a script holds, at any depth, and for a `Vec` field of a Rust
component (a `Vec<u8>` is one value: bytes mean something together only). A struct a script
holds is merged by its fields too. `merge = "keep"` or `whole`, and `[Merge(Keep)]` in
Ergon, keep the value whole.

Two limits. An element moved *and* renamed is one taken out and one added. And past 512
elements a list is one value, the player's kept whole: comparing two lists costs the product
of their lengths, and a load must stay short.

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
*W*(*e*, *c*, *p*), *L*(*e*, *c*, *p*)), the last only for a rule that computes with it, a
list's included.
*t* is the tolerance (0 by default, where any other bits differ) and *d* the greatest
distance between two of the value's numbers; for a rotation, the angle, and the
difference in length.

**Laying.** For such a leaf, with *w* the sheet's value, *l* the level's former one and
*l*′ = *L*′(*e*, *c*, *p*):

> (*S* ⊕ *L*′)(*e*, *c*, *p*) = *w* when *h*(*l*′) = *h*(*l*), else *m*<sub>c,p</sub>(*l*, *w*, *l*′),

with *m*(*l*, *w*, *l*′) = *w* for keep, *l*′ + (*w* − *l*) held to the field's type for
relative, max(*w*, *l*′) for highest. A leaf the sheet does not hold is *L*′'s.

**Lists.** Let *l*, *w*, *l*′ be lists of at most *N* = 512 elements. ν(*x*) is the name of
*x*, or none, and *x* ~ *y* when *h*(*x*) = *h*(*y*), or ν(*x*) = ν(*y*) and there is one. A
*pairing* of *l* with a list *s* is a partial injection π<sub>s</sub> from the places of *l*
to those of *s*. It is taken in four passes: the increasing one of greatest weight, where a
pair of equal elements counts (*N* + 1)², one of the same name *N* + 1, and either 1 more when
both stand at the same place, so no number of alike elements outweighs an equal one, and the
place settles a tie only; then, in each gap of it of one length on both sides and
with no name in it, place by place; then the equal elements left; then those left of one
name. The increasing pairing takes O(|*l*| · |*s*|) time and memory.

For a place *i* of *l*, with *w*<sub>i</sub> and *l*′<sub>i</sub> its elements in *w* and
*l*′ where paired:

> *m*(*l*, *w*, *l*′)<sub>i</sub> = *m*(*l*<sub>i</sub>, *w*<sub>i</sub>, *l*′<sub>i</sub>) when both are there;
> *w*<sub>i</sub> when *l*′ lacks it and *w*<sub>i</sub> ≠ *l*<sub>i</sub>; nothing otherwise,

and every element of *w* or *l*′ paired with none of *l* is in the result once. Since π is an
injection, nothing is lost that no side took out, and nothing is there twice. With *w* = *l*
the result is *l*′, and with *l*′ = *l* it is *w*: the third law below holds for lists too.
In a [merge of two branches](../how-to/save-and-load-scenes.md), the two results *m*(*l*, *w*, *l*′) and *m*(*l*, *l*′, *w*)
hold the same elements when neither disagrees, and may order those added at one place two
ways: the one of the smaller digest is taken, so both people get one file.

**Declarations.** Let *D* be how a script's component is declared: *D*<sub>L</sub> in the
level then, *D*<sub>W</sub> in the world, *D*<sub>L′</sub> in the level now. When
*h*(*D*<sub>L′</sub>) = *h*(*D*<sub>L</sub>), the level is read under *D*<sub>W</sub>; with
*L*′ = *L* that is the reading *S* was taken under, which the first law needs. Else a leaf
of *S* at field *p* takes the type *D*<sub>L′</sub>(*p*), and is left out when there is
none or the value does not fit it. Records saved under *D*<sub>1</sub> and *D*<sub>2</sub>
are joined under *D*<sub>1</sub> ⊔ *D*<sub>2</sub>: the fields of both, one they type
differently being of any type. Every cell of either is a cell of the join, so joining loses
nothing.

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
back. The same holds of a scene once its imprints are laid out: a loop that goes through
an imprint and the scene around it has at least one member the imprint moved, and that
one goes back to the parent its stamp gives it. Each step gives one edge back for good, so there are at most as many steps as moves,
and each costs at most the length of its loop.

**A photo.** Let *C* be a column, and *n(C)* how many worlds and photos hold it. Taking a
photo raises *n* of every column by one. A write to *C* from a world is made in place
when *n(C)* = 1; otherwise the world leaves *C* for a copy *C′* with *n(C′)* = 1, and
writes that. So no column with *n* > 1 is ever written: a photo, which writes nothing,
holds for ever the values of the moment it was taken. The entities' slots and their
persistent identities are held the same way.

Two holders of one column hold the same values, by construction: no date is compared to
know that nothing moved. The copies made for a photo are at most one per column, whatever
the number of writes. A component whose copy panics leaves both sides as they were: a
column is copied before any row of it moves, and every column of a page before a row is
taken out of it.

**A checkpoint.** Let *P* be a photo laid on a world *W*, and *W*′ the world after any play.
Going back gives *W*″, equal to *P* on every value, entity, id and identity, in one pass
over the pages and the entity slots: a column is taken back by its pointer, and no value is
copied. Three things only go forward, so that nobody takes one moment for another:

1. *The clock.* A column of *P* that is not the very one *W*′ holds is stamped with the
   tick of the return, so every observer sees it as written. The others keep their ticks:
   by the property above they hold the same values. One exception: a row written after
   an observer's last run at *P*, which that observer has seen since, is stamped too. What
   the observer made of it is undone, so it has to look again.
2. *The order of a page.* A page whose rows moved takes max(ω<sub>P</sub>, ω<sub>W′</sub>) + 1,
   so a pair (page, ω) names one state of its rows, ever.
3. *The ids.* The slot of an entity alive in *P* and destroyed since is **parked**: given to
   no one while *P* is laid, so bringing it back takes no id from anyone. The slot of an
   entity made since is freed, and given again under a later generation: its former id
   names nothing, for good.

Keeping forgets *P* and frees the parked slots, but those a photo below holds alive. The
world then holds the values it would hold had no checkpoint been laid.

**A game of several places.** Let *Z*<sub>o</sub> and *Z*<sub>c</sub> be the zones open and left,
*W*<sub>z</sub> the entities of *z* in the world, *W*<sub>g</sub> those of no zone, and *L*<sub>z</sub>
the file *z* was opened from. The save is the family of sheets

> *S*<sub>g</sub> = *W*<sub>g</sub> ⊖ *L*<sub>g</sub>, and for *z* in *Z*<sub>o</sub>, *S*<sub>z</sub> = *W*<sub>z</sub> ⊖ *L*<sub>z</sub>,

with, for *z* in *Z*<sub>c</sub>, the very bytes of the sheet it kept. The *W* are disjoint and cover
the world, since each entity is of one zone or of none, so no entity is in two sheets.

*Names.* A sheet calls *e*, outside its zone, by a name *n*(*e*): what it is called when it is a
traveller, else its identity *i*(*e*). The index keeps the pairs (*n*(*e*), *i*(*e*)) of each sheet. At the load,
a name goes to the identity the index gives when someone of the game has it; else, when no one has the
name as an identity, to the first of the travellers who bears it. As *i* is injective over the
game, and the save is refused if one identity is in two places, each reference comes back to
the entity it left, or to no one if that one is gone.

*Asleep.* Let *N* be all the identities the sheets name. The index keeps, for a zone left,
the entities of *N* ∩ *W*<sub>z</sub> alone. The load reserves |*N* ∩ *W*<sub>z</sub>| ids, not |*W*<sub>z</sub>|: what no one names is
found by no one, so giving it an id only as its zone opens cannot be seen.

*What left.* Write ℓ(*e*) for the place whose level brought *e*, and *A* for the entities *e* that are in
another place than ℓ(*e*), or in ℓ(*e*) again though its level, as last opened, lacks them. The game keeps, for *e* in *A*, *b*(*e*): what its level held of *e* and of all that hung from it,
down to the next traveller, when *e* was brought, or when it was last caught up. A tie, `Parent` or `Member`, to an entity
outside *b*(*e*) is left out: it says where *e* is, and that is the game's. With *w*(*e*) the entity as the sheet
of its place draws it, and *b*′(*e*) what its level holds today, the load reads

> *w*′ = *b*′ ⊕ (*w* ⊖ *b*), then keeps *b*′ in the place of *b*.

It is the merge of one place, applied to a part of a level. Hence, for *e* in *A*:

1. *Nothing moved, nothing changes.* If *b*′ = *b*, then *w*′ = *w* by the first law; the load does not even
   merge.
2. *The author's edits arrive*, on every value the player did not touch, by the third law.
3. *Once.* As *b*′ is kept, the next load over the same level is case 1: an edit is applied once, and
   a disagreement told once.
4. *Nobody is in two places, nor lost.* Let *b*′ hang *x* from *e*, *x* not in *A* and not gone with *e*. If the sheet
   of ℓ(*e*) hangs *x* elsewhere or erases it, *x* is that sheet's: *e* comes without it. If not, ℓ(*e*), read without *A*, drops *x* with
   *e*, and *x* comes with *e*. Both read the same sheet and the same level, so they agree, whichever opens first. When ℓ(*e*) is
   read and the place of *e* is not, *x* joins the set *V* of those that wait: it keeps its id, the save lists it, the sheet of
   ℓ(*e*) does not call it erased, and it leaves *V* as the place of *e* is read. ∎

The merge can close a loop no side holds, through an entity *e*'s level does not know. The author's moves on it are
undone one by one, the first in the order of the sheet, until none is left; the player's tree alone holds none.

An entity counts in *A* only while a sheet of the game draws it, so the dead take no room: the file grows with
|*A*|, not with the levels. Reading costs one level per level of origin met, and none when *A* is empty.

*One place.* Loading *S* over unchanged levels gives a world equal to the one saved on every value,
zone and reference, by the first law applied to each place.

*Directives.* Let *d*<sub>1</sub> … *d*<sub>n</sub> be the file's, each a partial function on saves, and *K* the names the save
*S* notes. The load reads, for *i* from 1 to *n*,

> (*S*, *K*) ← (*d*<sub>i</sub>(*S*), *K* ∪ {*i*}) if *i* ∉ *K* and *d*<sub>i</sub> is defined on *S*, else (*S*, *K*).

1. *Once.* A name enters *K* with its effect and never leaves it, and every save writes *K*. So over the
   whole life of a game each *d*<sub>i</sub> is applied at most once, whatever the number of loads.
2. *Whole or not at all.* *d*<sub>i</sub> works on a copy, which takes the place of *S* only when it ends well: where it is
   not defined, neither *S* nor *K* moved.
3. *Forgetting is never having done.* Let *S* = *W* ⊖ *L* and let *S*′ be *S* without the trait (*e*, *p*). For any
   level *L*′, *S*′ ⊕ *L*′ and *S* ⊕ *L*′ agree but at (*e*, *p*), where the first has the value of *L*′: a
   trait the sheet does not hold is the level's, by the definition of ⊕. ∎
4. *Moving keeps who is who.* `Moved` renames by an injective map *m*, from the ids of the entity and of all that
   hangs from it to those it has in its new level, and refuses when the sheet there speaks of one of them. So
   no two entities are given one id, and every reference to *e* becomes one to *m*(*e*).

*Cost.* None for a save that notes every name: no sheet is read for it. Otherwise each sheet is read once, whatever *n*, and
only those that changed are written again.

## What a save keeps that a scene never does

A component says what it is through its **provenance**. Authored and
tool-authored components are a scene's content. Runtime components — what the
engine computes or keeps while running — are never written to a scene. A few of
them are needed to *resume* a game rather than restart it, and declare
themselves **resumable**.

A Rust component says so with `#[component(provenance = Runtime, resumable)]`:
an audio source's `PlaybackState`, so a loaded game resumes each sound where it
was and a sound that already played does not play again.

A component can also name a function that says, entity by entity, whether there is
anything to resume: `resumable = path`. The two that hold a simulated body do.
`SimulatedTransform` is saved once the body lies elsewhere than the level put it, and
`BodyMotion` when it moves: a pushed crate loads where it was left, a thrown one goes on
flying. A crate nobody touched is not in the save at all, so moving it in the level still
moves it in every game. See [Physics](./physics.md#what-a-game-save-keeps-of-a-body).

The other resumable kinds are declared while the engine runs: a behavior's state companion, `Guard#state`, registered `Runtime` and resumable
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
holds it, whatever the encoding, and it is made while playing, so pressing Stop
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

The editor's Play button does not take a game save. It lays a
[checkpoint](#checkpoints) on the scene, and Stop goes back to it, then forgets it.
Stop throws away what the game did, and the next Play starts fresh, with `OnSpawn`,
never `OnLoad`: at the moment Play was pressed, no script had run yet. See
[the editor's play modes](../reference/editor.md#04--play-mode).

A game save, by contrast, is a file, and outlives the run. It never uses the
[snapshot encoding](./serialization.md#goals-and-encodings), even when asked
for the fastest load: it holds state the engine wrote while running, which a snapshot
refuses, so it is written compactly instead.

## In code

```rust,ignore
// Save the running game against the scene it was started from.
let save = world.save_game(scene_id, &scene_file, SerializationGoal::SmallestFileSize)?;

// Or, while frames run: file it, and read how it ended on a later frame.
let ticket = world.file_save_game(GameSave {
    path: "saves/slot_1.ksave".into(),
    // `None` for a game all in zones.
    level: Some(GameLevel { id: scene_id, file: Arc::clone(&scene_file) }),
    goal: SerializationGoal::SmallestFileSize,
});

// A point to come back to while the game runs, in memory.
world.lay_checkpoint()?;
world.return_to_checkpoint();

// Later — even after the author patched the scene — read it, checked, and load it back.
let save = read_save("saves/slot_1.ksave".as_ref())?;
let report = world.load_game(&save, scene_id, &scene_file)?;
for entry in &report.entries {
    log::info!("{entry}");
}
```

`SerializationService::saved_level(&save)` reads which scene a save was taken
against, so a loader can find the right scene file before loading; it is `None` for a game all in
zones. The levels of the zones are found by the engine, in the project's assets.

## Next steps

- [How-to: save and load scenes](../how-to/save-and-load-scenes.md) — scenes,
  game saves and stamps with the real API.
- [Serialization](./serialization.md) — records by name, persistent ids, the
  load report, encodings.
- [Zones](./zones.md) — levels opened, left and found again: a sheet for each.
- [Stamps](./stamps.md) — the other place a sheet is used: a copy over its stamp.
- [Scripting](./scripting/index.md) — what a script's saved state is, and how a body
  resumes after an edit.
