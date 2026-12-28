# Work with stamps

Make a stamp from part of a scene, place it, change one imprint, and decide
which changes belong to that imprint and which to every imprint. For what a
stamp *is* — links, overrides, derived ids — see
[Concepts: stamps](../concepts/stamps.md).

---

## Make a stamp

Two ways, both in the editor, both writing a `.kstamp` file — a compact scene
file holding the entity and everything under it:

- **Save as Stamp…** — right-click the entity in the Scene Tree. A file dialog
  asks where to write it.
- **Drag the entity onto a folder** of the Asset Browser. The stamp is written
  there, named after the entity.

The entity you made it from stays as it was: making a stamp does not turn it
into an imprint. Delete it and place the stamp if you want the scene to link
to the file.

## Place an imprint

- **Double-click** the stamp in the Asset Browser — the imprint appears at
  the scene's root.
- **Drag it into the viewport** — same, at the root.
- **Drag it onto an entity in the Scene Tree** — the imprint becomes that
  entity's child.

Each placement is a new imprint: a fresh root id, and members whose ids are
derived from it. **Duplicating** an imprint gives another imprint of the same
stamp, not a copy of its entities.

## Override a value

Select the imprint — or any entity inside it — and change a field in the
Inspector as you would anywhere else. The field gains a dot, and its card a
note: that value is now the imprint's own.

<div class="kp-figure-frame">

{{#include ../images/editor/inspector-stamp.svg}}

</div>

Moving, rotating or reparenting the imprint's root is never an override: where
an imprint stands is always its own. Scaling it is.

You can also add a component to an imprint, or remove one the stamp has. An
added component's card says **added**; a removed one shows as a **removed**
row.

## Take a change back: revert

| To undo… | Do |
|---|---|
| one field | click the arrow at the end of its row, or right-click → **Revert to stamp** |
| one component | hover its card header → the revert icon |
| a removed component | **Restore** on its removed row |
| everything on this imprint | **Revert all** in the imprint band |

Reverting takes the stamp's value as it is now.

## Share a change: apply

| To push… into the stamp | Do |
|---|---|
| one field | right-click it → **Apply to stamp** |
| one component | hover its card header → the apply icon |
| every override of this imprint | **Apply all** in the imprint band |

Apply writes the stamp file. Every imprint of that stamp in the open scene
follows within a few frames — keeping its own overrides — and every other scene
that links to it gets the change on its next load.

The same goes for a stamp edited any other way: saved again from another
entity, rewritten by a tool, brought back by Git, or a glTF exported again. You
do not reload the scene.

Apply refuses what cannot belong to a stamp: a value naming an entity outside
it (a parent that is not one of its members, a reference to something else in
the scene). It never writes the imprint's own placement.

## Find the stamp

The imprint band names the stamp — "Imprint of `guard.kstamp`", or "Part of
an imprint of" on a member. Click the name to select the stamp in the Asset
Browser.

## Spawn one from a script

A script holds a stamp in a field and spawns it while the game runs:

```text
behavior Gun {
    Stamp? bullet;   // chosen in the Inspector
    void Update(float dt) {
        if (JustPressed("fire")) {
            Spawn(bullet, Damage { amount: 3 }, at: Position());
        }
    }
}
```

1. Select the entity with the `Gun`. Its `bullet` field is an asset slot,
   reading `none — drop a stamp`.
2. Drag a `.kstamp` from the Asset Browser onto the slot — or click the slot
   and pick one. Only a stamp lights it.
3. Press Play.

`Spawn` places a **linked** imprint, its root at `at:`; `facing:` turns it, and
without it the root keeps the stamp's rotation and scale. A component given in
the call merges onto the root's. The entity it returns is the imprint's root,
named at once — the turn can keep it, `Set` it, `Raise` on it. A slot left at
`none`, or a stamp removed from the project, faults the turn, and the turn then
applies nothing. See [Writing components](../reference/ergon.md#writing-components).

An imprint spawned in play is gone at Stop, like everything play made. While it
is there, it follows its stamp's file like any other. A game save keeps it as a
link and its differences, so correcting the stamp corrects it in every save.

## Load scenes that link to stamps from code

A scene saved with imprints holds links, so whatever loads it must be able to
read the stamps. A shipped game does this already: the engine gives its world
a stamp source backed by the asset service. If you build a
`SerializationService` yourself, give it one:

```rust,ignore
use khora_io::serialization::AssetStamps; // the engine's source, over the asset service
use khora_sdk::SerializationService;

let service = SerializationService::with_stamps(Arc::new(AssetStamps::new(assets)));
let report = service.replace_world(&scene_file, world)?;
```

Any type implementing `StampSource` will do — the editor's reads the project's
files.

A service made with `SerializationService::new()` reads no stamps: it refuses
a scene that links to one, and leaves the world untouched.

## When something goes wrong

- **"the imprints of … stay as they are"** in the Problems tab — the
  stamp's file was edited, and does not read. The imprints keep the last version
  that did. Repair the file: they follow it, and the problem goes.
- **"its file changed since the imprint was laid from it"** on Apply — the
  stamp was edited and its imprints have not followed yet. Apply again a moment
  later, or repair the file if it does not read.
- **"the stamp took away … this imprint had changed"**, a warning on an entity — the
  edited stamp no longer has the member or the component, so the change made to it on
  this imprint went too. The warning goes with the next follow, or with the entity.
- **"the stamp … cannot be read"** on load — the file a link names is missing
  or broken. Nothing was loaded. Restore the file, or open the scene in a build
  of the project that still has it.
- **"the stamp … contains itself"** — a stamp cannot contain an imprint of
  itself, at any depth. The editor never writes one; a file that does is
  refused.
- **An imprint saved as plain entities** — its stamp could not be read when
  the scene was saved. It is linked again the next time you save with the
  stamp readable.

## See also

- [Concepts: stamps](../concepts/stamps.md)
- [Scenes and game saves](../concepts/saves.md)
- [Editor reference](../reference/editor.md#stamps)
