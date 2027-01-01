# Save and load scenes

This guide shows you how to write the world to a `.kscene` file and load it back,
how to save and restore a player's game against that scene, and how to keep old
files readable as your components change. For *why* it works this way, see
[Serialization](../concepts/serialization.md) and
[Scenes and game saves](../concepts/saves.md).

> **Prerequisites.** You have a populated `GameWorld`
> ([Spawn entities and move them](./spawn-and-transform.md)).

## Save the world

`SerializationService` saves a `World` to an in-memory `SceneFile`; call
`scene.to_bytes()` to get the bytes and write them to disk. You serialize the
`GameWorld`'s inner `World` via `world.inner_world()`. Never `unwrap()` the I/O —
handle the `Result`.

```rust
use khora_sdk::{SceneFile, SerializationGoal, SerializationService};

let service = SerializationService::new();
match service.save_world(world.inner_world(), SerializationGoal::HumanReadableDebug) {
    Ok(scene) => {
        if let Err(e) = std::fs::write("levels/level_01.kscene", scene.to_bytes()) {
            log::error!("failed to write scene: {e}");
        }
    }
    Err(e) => log::error!("failed to serialize scene: {e:?}"),
}
```

You pick a **goal** (your intent), and the service picks the matching encoding.
The header records which one, so loading never asks:

| Goal | Encoding | Pick it for |
|---|---|---|
| `HumanReadableDebug`, `LongTermStability` | JSON text | files in version control, files you read |
| `EditorInterchange`, `SmallestFileSize` | Khora's compact binary | the editor's own scenes, shipped levels |
| `PortableBinary` | MessagePack | files another tool reads |
| `FastestLoad` | snapshot | data the same build writes and reads |

The first three save components and fields **by name**, so the file stays
readable as your component types change.

`FastestLoad` is different: it writes a **snapshot**, positional and about nine times
faster to load, but readable only by a build whose component schemas are the same —
change a component and the snapshot is refused. Keep a named save beside it, and use
snapshots for what the same build writes and reads (a shipped build's data). To come
back to a moment of the running game, no file is needed: lay a
[checkpoint](../concepts/saves.md#checkpoints).

## Load the world

Parse the bytes into a `SceneFile`, then load it. `replace_world` swaps the world's
contents for the scene's; `load_world` brings the scene in beside what is already
there. Either way the load is atomic — a file that cannot be loaded leaves the world
untouched — and returns a report of what it adapted:

```rust
use khora_sdk::{SceneFile, SerializationService};

let bytes = match std::fs::read("levels/level_01.kscene") {
    Ok(b) => b,
    Err(e) => { log::error!("read failed: {e}"); return; }
};
let scene = match SceneFile::from_bytes(&bytes) {
    Ok(f) => f,
    Err(e) => { log::error!("invalid scene file: {e:?}"); return; }
};

let service = SerializationService::new();
match service.replace_world(&scene, world.inner_world_mut()) {
    Ok(report) => {
        for entry in &report.entries {
            log::warn!("level_01: {entry}");
        }
    }
    Err(e) => log::error!("failed to load scene: {e}"),
}
```

The report lists every place the save differed from today's code — a field that took
its default, one that was dropped, one read from its old name. An empty report means
the scene was read exactly as written.

## Save the player's game

A game save is not a scene: it holds how the running game differs from the scene
it started from, and names that scene. Keep the scene's asset id and file at
hand, and save against them:

```rust,ignore
use khora_sdk::{write_save, SerializationGoal};

match world.save_game(level_id, &level_file, SerializationGoal::SmallestFileSize) {
    Ok(save) => {
        if let Err(e) = write_save("saves/slot_1.ksave".as_ref(), &save) {
            log::error!("the game was not saved, the former file stands: {e}");
        }
    }
    Err(e) => log::error!("failed to save the game: {e:?}"),
}
```

`save_game` does the whole work in the call: right in a menu, too long for a running
frame. A game that saves while it plays files the save instead, and keeps the ticket:

```rust,ignore
use khora_sdk::{GameLevel, GameSave, SaveEnd, SerializationGoal};

// At the checkpoint. `level_file` is an `Arc<SceneFile>`.
self.saving = Some(world.file_save_game(GameSave {
    path: "saves/slot_1.ksave".into(),
    level: Some(GameLevel { id: level_id, file: Arc::clone(&self.level_file) }),
    goal: SerializationGoal::SmallestFileSize,
}));

// On each later frame:
if let Some(ticket) = self.saving {
    match world.take_save_outcome(ticket) {
        None => {} // still being written
        Some(Ok(SaveEnd::Written(left_out))) => {
            self.saving = None;
            for entry in &left_out { log::warn!("not saved: {entry}") }
        }
        // A newer save of the same file is on its way: its own ticket answers.
        Some(Ok(SaveEnd::Replaced)) => self.saving = None,
        Some(Err(e)) => {
            self.saving = None;
            log::error!("the game was not saved, the former file stands: {e}");
        }
    }
}
```

To let the player try a fight again without a file, lay a
[checkpoint](../concepts/saves.md#checkpoints) and go back to it.

The file holds the world as it was when you filed the save. It is written whole or not at
all, and a save filed just before quitting is still written. See
[Saving while the game runs](../concepts/saves.md#saving-while-the-game-runs).

To restore it, read the save, load the scene file it names, then the save on top:

```rust,ignore
let save = match read_save("saves/slot_1.ksave".as_ref()) {
    Ok(save) => save,
    // Damaged, and the save before it reads: ask the player whether to go back to that one.
    Err(SerializationServiceError::NotRead { why, former: Some(former), .. }) => {
        return self.offer(former, why);
    }
    Err(e) => return Err(e),
};
let level_id = service.saved_level(&save)?; // which scene to open
let level_file = /* read the scene with that id */;

match world.load_game(&save, level_id, &level_file) {
    Ok(report) => for entry in &report.entries { log::info!("restore: {entry}") },
    Err(e) => log::error!("failed to restore the game: {e}"),
}
```

A save given with another level's id is refused, and nothing is loaded.

The scene is read **as it is now**: if you patched the level since the save was
taken, every value the player's game did not touch takes your patch. Scripts are
restored part-way through what they were doing, and run `OnLoad` before anything
else. Like every load, `load_game` either succeeds or leaves the world exactly as
it was.

### Go on without a mod

A save may link to a stamp or a level the player no longer has: a mod taken off. The load fails, and
its error says all that is missing. Ask the player, then load without it:

```rust,ignore
let refused = match world.load_game(&save, level_id, &level_file) {
    Ok(report) => return Ok(report),
    Err(refused) => refused,
};
let missing = refused.missing().to_vec();
if missing.is_empty() || !self.player_goes_on_without(&missing) {
    return Err(refused);
}
world.load_game_without(&save, level_id, &level_file, &missing)
```

`file_load_game_without(&save, level, &missing)` does it while frames run.

What depended on the mod is dormant, and whole again once a save is loaded with it. To show it to
the player, look for the `Dormant` component:

```rust,ignore
for (entity, dormant) in world.query::<(EntityId, &Dormant)>() {
    self.mark_as_missing(entity, &dormant.needs);
}
```

A [zone](../concepts/zones.md) left may lack something too, told by the outcome of `open_zone`. Call
`world.go_without(&missing)`, then open it again. See
[When a mod is gone](../concepts/saves.md#when-a-mod-is-gone).

### Save what no entity holds

Quests, a play clock, what the player unlocked: declare the value once, and it is saved,
loaded and [gone back to](../concepts/saves.md#checkpoints) with the world.

```rust,ignore
use khora_sdk::register_save_section;

#[derive(Clone, Default, Serialize, Deserialize)]
struct QuestLog {
    done: Vec<String>,
    #[serde(default)] // added after the first saves: older ones still load
    gold_found: u32,
}
register_save_section!(QuestLog, "quest_log");

// Anywhere the runtime is at hand:
let quests = runtime.resources.get::<Arc<RwLock<QuestLog>>>();
```

- The name, `"quest_log"`, is what the save holds: rename the type as you like, never the name.
- It holds plain values. For an entity, keep its `PersistentId`; for an asset, its uuid. The
  engine refuses to start with a section that could hold an `EntityId` or an `AssetRef`.
- Let its lock go before you save, load or lay a checkpoint: each of them takes it.
- For a new game, call `world.reset_sections()`.

To make the value yourself, insert your own `Arc<RwLock<QuestLog>>` in `EngineApp::provide`: that
one is saved. `provide` runs after `setup`, so what `setup` wrote in the engine's is not in yours.

See [What a game keeps outside its world](../concepts/saves.md#what-a-game-keeps-outside-its-world).

### While frames run

`load_game` reads, checks and places everything on the frame it is called in, so
the game stops for as long as that takes. A running game files the load instead,
and keeps playing while it is prepared:

```rust,ignore
// When the player picks a slot: file it, and keep the ticket.
let level = GameLevel { id: level_id, file: Arc::clone(&self.level_file) };
self.restoring = Some(world.file_load_game(&save, Some(level)));

// On each later frame:
if let Some(ticket) = self.restoring {
    match world.take_load_outcome(ticket) {
        None => {} // still being prepared, or not landed yet
        Some(Ok(report)) => {
            self.restoring = None;
            for entry in &report.entries { log::info!("restore: {entry}") }
        }
        Some(Err(e)) => {
            self.restoring = None;
            log::error!("failed to restore the game: {e}");
        }
    }
}
```

The load is prepared off the frame by the `loading` family and lands at a later
frame's boundary, atomically, like any load. Loads land in the order they were
filed. A tool loading a scene beside or instead of the world files it with the
`SceneLoadHub` itself (`file`, `take_outcome`, `cancel`); a cancelled load lands
nothing and has no outcome, so stop asking for it. See
[Serialization — loading while frames run](../concepts/serialization.md#loading-while-frames-run).

There is no file convention for saves — `save_game` hands you a `SceneFile`
whose header reads `KHORASAV`, `file_save_game` and `write_save` write it at the path you give, and
which folder that is stays the game's decision. The save replaced is kept beside it, as
`<name>.previous`: leave it out when you list the slots. A save
never uses the snapshot encoding: asked for `FastestLoad`, it is written
compactly.

### A game that opened zones

Nothing more to do: the [zones](../concepts/zones.md) are saved with the game and come back with it,
open or left as they were. The engine finds their levels by itself, in the project's assets.

A patch reaches what changed place too. Correct the player in the first level, and a player
saved in the third is corrected. See [What left its level](../concepts/saves.md#what-left-its-level).

A game whose levels are all zones has no level of its own: pass `level: None` to
`file_save_game`, and `None` to `file_load_game`. See
[A game of several places](../concepts/saves.md#a-game-of-several-places).

## Go from level to level

Open a level as a [zone](../concepts/zones.md) by its asset id, and close it when the player
is gone. Opened again, it is as it was left.

1. Put a `Traveller` on what goes along, in every level that places it:

   ```rust
   world.add_component(player, Traveller { name: "player".into() });
   ```

2. Open the next level, and wait for it:

   ```rust
   let ticket = world.open_zone(cave)?;
   // … each frame:
   if let Some(outcome) = world.take_load_outcome(ticket) {
       outcome?; // why it did not open; nothing changed then
       world.close_zone(ZoneId::of_level(wood));
   }
   ```

3. Say where new things belong, if two stay open: `world.set_active_zone(Some(ZoneId::of_level(cave)))`.

`close_zone` returns `false` for a zone that is not there. `zones()` lists them all, and why
one that was left could not be written, if it could not.

## Scenes that link to stamps

A scene the editor saved holds its [imprints](../concepts/stamps.md) as
links. Loading it needs the stamps: a shipped game's world has them, but a
service you build yourself must be given a source with
`SerializationService::with_stamps`. A service from `new()` refuses a scene
that links to a stamp — see
[Work with stamps](./work-with-stamps.md#load-scenes-that-link-to-stamps-from-code).

## Two people, one scene

You move a tree while a teammate, on another branch, dims the lamp beside it.
Git cannot put the two together: a scene file is not lines of text. The editor
can, because it knows entities and values. A project the hub creates already
asks Git to call it, with two lines in `.gitattributes`:

```text
*.kscene -text -diff merge=khora
*.kstamp -text -diff merge=khora
```

An older project needs the same two lines, added by hand. Then each person says
once, on their machine, which program `khora` is. Git never takes that from a
project, as it would let a project run a program of its choice:

```bash
git config --global merge.khora.name "Khora scene merge"
git config --global merge.khora.driver '"/path/to/khora-editor" merge %O %A %B %P'
```

From then on, `git merge`, `git rebase` and `git pull` merge scenes and stamps.
Without this step Git keeps your file as it was and marks it as a conflict.

**What merges by itself.** Everything only one of you changed: two entities, two
components of one entity, two fields of one component, two members of one
[imprint](../concepts/stamps.md), entities both of you added. So does a field
declared `merge = "relative"` or `"highest"`, by [its rule](../concepts/saves.md), and a
list you both changed, [by its elements](../concepts/saves.md#a-list-both-changed).
Two people who each merge the other's branch end with the same file.

When the two sides give one script field two different `[Merge]` rules, ours stands and the
merge says so; the values each side wrote in that field are merged as usual.

**What is a conflict.** The two changes cannot both stand, so one is kept and Git
is told:

| What happened | What is kept |
|---|---|
| You both changed the same value, or the same value of one element of a list | Yours; in a list, what each did to the other elements stands |
| One erased an entity, the other changed it or something under it | The entity, with all that was under it |
| One took a component off, the other changed it | The component |
| The two changes together make a value the component's check refuses | Your component, whole |
| Your move and theirs hang two entities under each other | Your move |
| One changed a script's field, the other gave that field a type the value has no form in | The new type; the value is lost, and the line says so |
| One detached an [imprint](../concepts/stamps.md), the other changed it | What you did to it |

Git prints one line for each, naming the entity, the component and the field:

```text
[WARN] khora_editor::merge_driver: levels/forest.kscene: "Lamp" (0x1c0f3a5e77d20b41), `PointLight.intensity`: both changed it, ours is kept
```

The file is whole and opens in the editor even then. Open it, set what you
want, save, and `git add` it. During a `git rebase`, *ours* is the branch you
rebase onto, as everywhere in Git.

**What a merge does not see.** It reads the three versions of the file and never
the stamps they link to, which may be in the middle of the same merge. An entity
you hung under a member of an imprint your teammate erased comes back as a root,
and the editor says so when it opens the scene.

## Keep old saves readable when you rename

Rename a component or a field and say what it was called; saves written before the
rename keep loading:

```rust
#[derive(Component, Clone, Default)]
#[component(formerly = "Health")]
pub struct Vitality {
    #[component(formerly = "hp")]
    pub points: f32,
}
```

A component type you delete on purpose is declared **retired**, so old saves
holding it load, skip it, and say so in the report:

```rust
inventory::submit! {
    khora_data::scene::RetiredComponent { name: "Glow" }
}
```

Any other component name the engine does not know makes the load fail with an
error naming it — the world is left as it was. Fields need nothing: one the
code gained takes its default, one it lost is dropped, both reported.

## Play and Stop are not a save

The editor lays a [checkpoint](../concepts/saves.md#checkpoints) on the scene at **Play**
and goes back to it at **Stop**, so gameplay never changes the authored scene. Stop throws
the game away, and the next Play starts fresh, its bodies at rest.

## Expected result

`save_world` produces a `.kscene` file (JSON text under the readable goals, binary
otherwise) beginning with the `KHORASCN` magic; loading it into a fresh world reproduces
the same entities, with the same persistent ids, and their saved components. A corrupt,
truncated or outdated file is reported through the `Result` rather than panicking.

## Related

- [Serialization](../concepts/serialization.md) — records, pages, atomic loading.
- [Scenes and game saves](../concepts/saves.md) — what a save holds and how it merges.
- [Work with stamps](./work-with-stamps.md) — make, place, override, apply.
- [File formats](../reference/formats.md) — the header, the three encodings and the snapshot.
- [Spawn entities and move them](./spawn-and-transform.md) — build the scene you save.
- [`SerializationService` reference](../reference/sdk.md) — goals and error types.
