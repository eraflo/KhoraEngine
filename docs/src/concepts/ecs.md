# Data and the ECS (CRPECS)

<p class="kp-lede">Picture a game's world as a filing room. Every thing in the game — a lamp, a player, a sound — is a number on a list, and what it is made of is written on cards: where it stands, what it looks like, how heavy it is. Cards of the same kind are filed together in drawers, so a clerk who needs every position in the room opens one drawer and reads it top to bottom. Khora's data layer is that filing room, built so that adding a card, finding a drawer and copying a whole drawer to disk are all cheap.</p>

This page explains how the engine stores its data, why it is shaped that way, and
what the shape gives the rest of the engine. For the steps to define a component,
see [How-to: add a component](../how-to/add-a-component.md); for the type-level
facts, the rustdoc on `khora_data::ecs`.

---

## Why a custom ECS

An **ECS** (entity–component–system) stores a game as **entities** — identifiers
with no data of their own — and **components** — plain data attached to them —
and runs **systems** over every entity that holds a given set of components.

Khora's is **CRPECS** — *Chunked Relational Page ECS*. Its storage is **chunked**
into pages, the link between an entity and its data is **relational** (an entity
is an identifier, never a pointer), and the **page** is the unit of everything:
iteration, compaction, change tracking, saving.

The engine needs three things at once from its storage:

- adding or removing a component must cost a bounded amount of work, not a pass
  over the world;
- a system must read its components in long contiguous runs, the way the
  processor's cache and its vector instructions want them;
- the data's *layout* must be able to change under the hood without changing what
  the data means — the promise of [AGDF](./agdf.md).

A sparse-set ECS makes the first cheap and the second costly; a pure archetype
store does the reverse. CRPECS groups an entity's components by **semantic domain**
(below), so a structural change moves one row of one domain, while each page stays
dense.

## The storage model

A `World` holds three things: an **entity store**, a **component registry** and
the **pages**.

<div class="kp-figure-frame">

{{#include ../images/data/world-pages.svg}}

</div>

**Entities** are an index and a **generation**. When an entity is despawned and
its slot reused, the generation moves on, so an old `EntityId` fails its lookups
instead of naming whatever lives in the slot now. For each domain the entity has
components in, the store records the page and the row holding them.

An `EntityId` means nothing once its world is gone. What a save knows an entity by
is its **`PersistentId`** (`khora_core::ecs::PersistentId`), which the `World`
keeps beside each live entity — not as a component, so no query sees it. Its 64
bits hold two namespaces: the *authored* one (random 63-bit ids drawn when the
editor creates an entity, so two people adding entities on two branches do not
collide, and ids derived with `within` or `named`), and the *created* one, marked
by the top bit, numbered by the world for entities the game spawns, and given
only the first time something asks. `World::persistent_id` and
`World::entity_with_id` translate between the two. How a scene is written down by
these ids is the subject of [Serialization](./serialization.md).

**Reserved ids.** An entity's id can be taken before the entity exists, by code
that does not hold the `World`: a script spawning an entity names it at once, so
its later commands in the same turn can use it; a scene load prepared on another
thread holds one id per entity it will add. A **reserved** id is not alive — no
query, `get` or spawn sees it — and is never the id of a live entity or of
another reservation. It becomes an entity only when its owner spawns it there
(`World::spawn_at`), or goes back unused:

- a script's reservations (`World::reserver()`) are settled each frame: the ids
  its commands spawned live, the others are released at the frame's end, keeping
  a few (at least 16) ready for the next frame;
- a load's reservations are held in a `ReservationHold`
  (`World::hold_reservations()`), across frames, until the load commits;
  dropping the hold gives back every id not committed.

An id given back that never lived is handed out again as it is; a slot freed by
a despawn comes back with its generation moved on, so an old id never names its
new owner.

One reserved id is special: the **nowhere** entity, reserved once when the world
is made, never alive and never spent (`World::nowhere_entity()`). A saved
reference to an entity a load does not hold is bound to it, so it can never come
to name an entity spawned later (see
[Serialization](./serialization.md#pages-persistent-ids-provenance)).

**Components** are plain data tagged with `#[derive(Component)]`. The derive
generates the component's serialisable mirror and its `From` conversions, and
registers the type through `inventory`, so `World::new` finds it with no list to
maintain. It generates a mirror rather than relying on reflection: two structs kept
by hand drift apart, and reflection would allocate on the hot path.

The same derive carries what saving and checking need to know, as attributes:

- `domain = …` — the component's semantic domain. Without it the type is not
  registered and `World::spawn` refuses it.
- `provenance = …` — who writes it (below).
- `resumable` — runtime state a **game save** keeps anyway, because play cannot
  resume without it: an audio source's `PlaybackState`, and a behavior's state
  companion, declared while the engine runs. `resumable = path` names a function that
  says, entity by entity, whether there is anything to resume: a body's
  `SimulatedTransform` once it was moved.
- `formerly = "OldName"` — on the type or on a field: a save written under the
  older name still loads, read as today's name and reported as renamed.
- `check = Type::check` — a function naming the values the engine cannot use
  (a camera's near plane at 0). A check never rewrites nor refuses a value: a
  load reports it, the running world reports it to `Problems`, the inspector
  shows it under the field.
- `layout = "soa"` — a field-split column (see [AGDF](./agdf.md)).

The derive also gives the component its own serde impls, in its mirror's form:
`Serialize` writes the fields the mirror saves, borrowed in place, and
`Deserialize` reads the mirror back. A component held as a field of another is
written as its mirror would be, and a component derives no `Serialize` of its
own. The **references** a component holds are what its saved form names (see
[Assets](./assets.md#references-held-by-fields)): every component registers
itself, and it is a holder of references when its traced schema can name an
asset, whatever type holds the reference (an `AssetRef`, an `Option`, a struct
or an enum of yours, an alias).

A component's fields are read back by the shape their types declare, so three serde
shapes are refused anywhere in them: an internally tagged enum
(`#[serde(tag = …)]`), an untagged enum (`#[serde(untagged)]`) and a flattened field
(`#[serde(flatten)]`). Serde reads each by asking the input what it holds, which
loses what a save tells its reader. The engine refuses such a component when it
boots, naming it and the shape (see
[Serialization](./serialization.md#shapes-a-saved-value-cannot-hold)). An externally
tagged enum, serde's default, or an adjacently tagged one reads by its declared
shape.

What these change on disk, and why a removed type has to be declared retired, is
covered in [Serialization](./serialization.md) and
[How-to: add a component](../how-to/add-a-component.md).

### Provenance

A component's **provenance** says who writes it, and so what the engine may do
with it on your behalf:

| Provenance | Example | Offered in *Add Component* | Copied when an entity is duplicated | Saved |
|---|---|---|---|---|
| `Authored` (default) | `Transform`, `Collider` | yes | yes | in scenes |
| `ToolAuthored` | `Parent`, set by dragging in the scene tree; `Imprint` and `Member`, set by laying a [stamp](./stamps.md) | no | yes | in scenes |
| `Derived` | `GlobalTransform`, recomputed from `Transform` and `Parent` | no | no | never |
| `Runtime` | `PhysicsDebugData` | no | no | in game saves, if `resumable` |

Provenance is a different question from the [domain](#semantic-domains), which
says who *reads* a component. `Transform` and `GlobalTransform` share a domain —
both spatial — but a person writes one and the engine recomputes the other each
frame. `Collider` and `PhysicsDebugData` share the physics domain, but one is an
input and the other debug output. Without provenance, *Add Component*, duplicate
and scene save would each keep their own list of what to leave out, and none of
them would know a component defined outside the engine.

A tool-authored component is saved and copied, but never offered by hand: an
empty `Parent` added from a menu means nothing. A derived one is never copied,
because a copy would be stale until recomputed.

### Registration

A component is stored only if its type is registered — by the derive, or in
`World::new` for the few written by hand. `World::spawn` panics on one that is not, and on a bundle
naming a component twice; `World::try_spawn` returns the error instead
(`SpawnError::ComponentNotRegistered`, `SpawnError::ComponentNamedTwice`), before
anything is allocated. An unregistered component, stored, would sit where no query
or `get` could reach it. It is a programming error, the same every time the code
runs, so it is refused at once rather than left to be found later.

A registration also publishes the component's **shape** (`ComponentShape`): its
fields by name, each with its Rust type as written, `#[component(skip)]` fields
left out; an empty list is a [marker](#markers). The few hand-written
registrations whose value is one of several forms (an asset reference,
`AssetRef<Mesh>`, `AssetRef<Box<dyn Material>>`) say `Opaque`. Scripts read the engine's components through it: the
`engine/components.erg` module a script imports is generated from the shapes, so
a misspelt field is refused when the script compiles.

### Pages

A **page** (`ComponentPage`) belongs to one [semantic domain](#semantic-domains) and
holds the rows of the entities that share one **signature** — one exact set of that
domain's component types, [markers](#markers) left out. It keeps one column per
component of the signature, the entity of each row, and a tick per row and column
(see [Knowing what changed](./change-detection.md)). Rows are dense: a page has no
holes to skip.

An entity's components are grouped **by domain**: each group is one row, in a page
whose signature is that group. An entity has a row in each domain it has components
in, and nowhere else: one with no component has no row at all. However it came to
be — spawned as a bundle, built one component at a time, loaded, copied — the same
components give the same rows. Adding or removing a component moves only the row of
that component's domain; the entity's other rows stay where they are, and whoever
watches the other domains sees nothing:

<figure class="kp-steps">
<div class="kp-figure-frame">

{{#include ../images/data/migration.svg}}

</div>
<ol class="kp-steps-text">
<li><strong>One row per domain.</strong> e7's physics components sit in one row of page P, whose signature is <code>RigidBody</code> alone.</li>
<li><strong>A <code>Collider</code> is added.</strong> e7's physics row is copied into page Q, the new value beside it, and its location points there. The old row stays behind as an orphan: no location names it, so every query skips it.</li>
<li><strong>Maintenance reclaims it.</strong> At the end of a frame, the orphan is removed and the page's last row takes its place. The order changed, so the domain's epoch rises.</li>
</ol>
</figure>

`World::remove_component_domain::<C>` drops every component of `C`'s domain from
an entity in one step: its location in that domain goes, and the row waits for
compaction. Nothing is copied.

### Markers

A **marker** is a component with nothing in it: a Rust type without fields, such as
`AudioListener`, or a component a script declares without any. All it says of an entity
is that the entity holds it: asleep, selected, on the ground. Such marks are put on
and taken off often, some of them every frame, so they are not filed like the
rest. A page keeps one **bit per row** for each marker its rows have held, beside its
columns, and the marker is not in the page's signature:

<figure class="kp-steps">
<div class="kp-figure-frame">

{{#include ../images/data/markers.svg}}

</div>
<ol class="kp-steps-text">
<li><strong>Marks beside the rows.</strong> The page is chosen by <code>RigidBody</code> alone. Each row says for itself which marks it holds: e3 is <code>Asleep</code>, nobody is <code>Grounded</code>.</li>
<li><strong>e7 touches the ground.</strong> <code>Grounded</code> is put on: one bit is set in e7's row. No row moves, the page's order stays, and the domain's epoch rises.</li>
<li><strong>e7 jumps.</strong> The bit is cleared and the epoch rises again. Nothing was left behind, so maintenance has nothing to reclaim.</li>
</ol>
</figure>

Entities that differ by their markers alone share a page, so marks do not scatter the
world over many small pages. Everything else is as for any component: `get`, queries,
`Without<T>`, `Changed<T>`, scripts, the inspector and scenes read a marker the same
way. When an entity's row moves, its marks go with it. An entity whose only components
in a domain are markers has a row there too, in the page of that domain whose
signature is empty.

A declared component that gains its first field stops being a marker, and one that loses
its last becomes one: the entities that hold it keep it either way.

### Zones

A **zone** is one opening of a level: the forest you walked into, a dungeon loaded
beside it. An entity is of one zone, or of the game itself, like the hero, and
`World::zone_of` tells which. A zone leaves the world all at once
(`World::take_zone_out`), comes back as it was (`put_zone_in`), or is dropped for good
(`forget_zone`). While it is out, its entities' ids are held back, so nothing else takes
them, and `World::is_asleep` says it of one. A game does not call these: it [opens and closes levels](./zones.md), which does.

Which zone an entity is of follows from how it came:

| The entity… | …is of |
|---|---|
| is put under a parent | the parent's zone, with everything beneath it |
| is made by a script's behavior on another entity | that entity's zone; its last one, if it died in the same frame |
| is made otherwise | the **active** zone (`World::set_active_zone`), the game's when none is |
| is taken off its parent | the zone it was of; the active one, if it was the game's |
| holds a script system's state | the game's, always |

`World::move_to_zone` says otherwise, for an entity that is no other zone's child.

To leave fast, the rows of a zone must sit together. But a page per zone and per
signature would scatter a world of many small zones over as many tiny pages, and a query
pays for each page it visits. So the rows of one signature are on three sorts of page:

- **the game's**, for entities of no zone;
- **shared**, for the zones with few rows of this signature;
- **a zone's own**, once it has 128 of them.

<figure class="kp-steps">
<div class="kp-figure-frame">

{{#include ../images/data/zone-pages.svg}}

</div>
<ol class="kp-steps-text">
<li><strong>Small zones share a page.</strong> The hero sits on the game's page. The forest and the cave have few entities with these components, so their rows sit together.</li>
<li><strong>The forest grows.</strong> It has enough rows for a page of its own. Maintenance moves them there, a bounded number per frame.</li>
<li><strong>Each zone where it fits.</strong> New trees go straight to the forest's page. If the forest shrinks to a quarter of that size, its rows go back to the shared page.</li>
<li><strong>The forest leaves.</strong> Its page is taken out whole, no row looked at. Rows it had left on the shared page would have been copied out one by one.</li>
</ol>
</figure>

This is layout and nothing else: an entity keeps its id, its values and its ticks when
its row moves, so no observer hears of it, and a query reads the three sorts alike. A
world that opens no zone has the game's pages alone.

### What a page guarantees

**A column always holds one value per entity of its page.** A component's code — its
`Clone`, its `Drop`, its column hooks — is ordinary safe Rust, so the engine never
relies on it being right. A row whose value could not be written, or was written twice,
is refused by a panic naming the component, and what was already written of it is taken
back; a removal goes through every column even when a value's `Drop` panics. A mistake
there can spoil that component's own values, never another component's, and never reads
outside a column.

**A page describes itself.** Its columns are keyed by the component's own
**`ComponentKey`** — a Rust component's `TypeId` — so reading a column needs the
page and the key, never the `World` that filled it, and a component has the same
key in every world. A column is found in constant time whatever the page's width:
the key is already a hash, and the page's map keeps it as one (`KeyHasher`)
instead of hashing it again. A query finds its columns once per page, then reads the
rows one after the other without looking anything up.

**The vtable.** The registry holds one `ComponentVTable` per component: its key,
its one short name (what scenes, the editor and scripts call it), its domain, its
layout, its provenance, whether it is resumable, and the operations storage needs
on its columns — create one, copy a row into another page. Storage calls those
operations and never learns a column's concrete type; that is what lets a
field-split column and a plain `Vec<T>` sit side by side, and what lets a
component exist with no Rust type at all. The same table reads and writes a
component's fields one at a time, by slot — what a script's
`e.Set(Health { current: 5 })` becomes at the frame boundary: the one field
written in place, nothing cloned — and takes a typed copy of a column that can be
read row by row without the `World`. What a field is to a script is decided once,
by its Rust type (`ScriptField`): a type that would not survive the trip, such as
`u64` or `f64`, is out of a script's reach.

**Components declared while the engine runs.** A script can declare a component
that no Rust type stands for. It is registered with its fields and its domain,
keyed by `ComponentKey::named(name)` — a stable hash of its name, the same in
every world and every run — and stored in its domain's pages beside the Rust
components, migrating with its entity as they do. Its rows pack each fixed-size
field inline and keep strings, arrays and structs beside them, deep-copied with
the row. Changing its fields (a script reload) rebuilds every row by field name: a
field keeps its value while its name and kind are unchanged, and takes its default
otherwise. A name belongs to one component only, Rust or declared, and two Rust
types with one short name are refused when the world is built.

## Semantic domains

Every component declares one **`SemanticDomain`** — `Spatial`, `Render`, `Audio`,
`Physics`, `Ui`, `Script`. The domain decides which pages hold it and which
consumers care when it changes.

The `World` keeps, per domain, the set of entities that have components in it.
A query's plan takes the domains of its terms: a query within one domain walks
that domain's pages only, so a render extraction never touches UI pages. A query
spanning several domains is **transversal**: one of them drives, and the others are
looked up per entity. The driver is the domain with the fewest rows to walk, counted
on the pages that match the query's terms in that domain; on a tie, the first domain
in the order above. For each of its rows, the query checks that the entity is in
every other domain it names, then reads each term from the entity's own location.

The driver is chosen again at every run, from the world as it is: asking for the one
listener among a hundred thousand transforms walks one row. Nothing in that choice,
nor in how a scene loads, is random, so the same world, built by the same steps, is
walked in the same order at every launch.

Domains are also the coarsest unit of *change tracking*. The `World` keeps a
**change epoch** per domain: the tick of the latest write to one of its values, or
of the latest move of a row of one of its pages — a spawn, a despawn, a component
added or removed, a compaction that reorders rows. Handing out writable access
(`get_mut`, a mutable query) moves nothing: only a write does. The epoch is read in
O(1).

The contract is one-sided. Equal epochs across two reads *guarantee* the domain's
data — and its iteration order — is unchanged; a different value means only
"possibly changed". A raise too many is harmless, while a *missed* one would leave
a consumer stale. Epochs are read with `World::domain_epoch(domain)` and paired with
`World::instance_id()`, so epochs of two different `World`s never compare equal.

Finer answers — *which* rows of a component changed since a given moment — come
from the ticks every page keeps beside its columns, and the `Changed<T>` query
term: see [Knowing what changed](./change-detection.md).

The first consumer of the epochs is the [Flows](./agdf.md#flow-view-caching--per-domain-change-epochs):
a Flow that can name all of its inputs folds their domains' epochs into a cache
key, and on an unchanged frame republishes its previous View instead of projecting
it again.

## The hierarchy

Entities form a tree: a wheel under a car, a sword under a hand. The tree is
stored twice, once on each side of every link, so both questions are cheap —
"who is my parent?" and "who are my children?":

| Component | On | Holds | Provenance |
|---|---|---|---|
| `Parent` | the child | its parent | `ToolAuthored`: saved |
| `Children` | the parent | its children, in order | `Derived`: never saved, built from the `Parent`s |

Two copies can disagree, so one function writes both: `World::set_parent(child,
parent)`. It takes the child out of its former parent's `Children`, then sets its
`Parent` and appends it to the new parent's `Children` (`None` makes it a root).
It refuses — returns `false`, touching nothing — a missing entity, an entity as
its own parent, and a parent that is already beneath the child: the tree never
holds a cycle. Writing `Parent` by name goes through it, and `Children` cannot be
written by name at all; a script asking for a cycle is refused with an error
(`WouldCycle`). A load reads the tree from the saved `Parent`s, refuses a file
whose `Parent`s form a cycle, and builds each `Children` in the saved order.

**One zone per branch.** `set_parent` also brings the child, with all beneath it, into its
new parent's [zone](#zones): a zone never leaves with half a branch.

**Removing a branch.** `World::despawn` removes one entity and touches no other:
its children keep a `Parent` naming it, and its parent's `Children` still lists
it — dead ids, which fail every lookup. To remove an entity with everything
beneath it, call `World::despawn_subtree(root)`: it collects the whole branch
first, takes the root out of its parent's `Children`, then despawns each entity,
and returns how many went. A script's `Despawn` removes the subtree.

**Where things are in the world.** `Transform` is where an entity stands
relative to its parent; `GlobalTransform`, where it stands in the world, is
derived from the chain of `Transform`s each frame by `transform_propagation`.
Being derived, it is never saved, so a loaded entity arrives without one. The
`ensure_global_transform` DataSystem gives one to every entity holding a
`Transform` and lacking it, early in `PostSimulation`, seeded from the entity's
own `Transform` rather than the origin — so an entity does not slide in from the
origin on its first frame.

## Queries and SoA versus AoSoA

Queries are typed and borrow-checked at compile time. A query asks for a tuple of
terms, and its plan picks every page where a row can hold the components it needs. A
[marker](#markers) it names is then asked of each row:

```rust
for (transform, mut global, _) in
    world.query_mut::<(&Transform, &mut GlobalTransform, Without<Parent>)>()
{
    global.set_if_neq(GlobalTransform(transform.to_mat4().into()));
}
```

Reading and writing are two doors:

- `world.query` takes `&World` and accepts only read-only terms: `&T`,
  `Option<&T>`, `EntityId`, `Without<T>`, `Changed<T>`, `Soa<T>`. Asking it for a
  `&mut T` is a compile error.
- `world.query_mut` takes `&mut World`. A `&mut T` term yields a `Mut<T>` guard,
  which reads like a `&mut T` and stamps the row as changed on its first write;
  `set_if_neq` writes only a value that differs, so a still scene raises nothing.
  It panics on a query naming one component twice, which would hand out two
  references to one value.

A query skips the orphan rows a migration left behind, so it never yields an
entity twice. Spawning is held to the same rule as adding: `world.spawn` panics on
an unregistered component, `world.try_spawn` returns the refusal.

**Writing a column at once.** A script that sets the same fields on many
entities in one turn hands the frame one batch, not one command per entity.
`World::write_column(component, slots, rows)` writes the given field slots of
each listed entity: it sorts the rows by page and row, so the write sweeps
memory in order, and writes each run of one page in one call. Of two rows for
one entity, the later wins. Each row written is stamped, as a guard's write is;
nothing moves, so no page's order changes. It returns what it did
(`ColumnWriteReport`): the rows `written`, the `missing` ones — an entity gone,
or without the component — and the `refused` ones, whose width or a field's
value did not fit; a refused row is skipped whole.

Underneath, a default column is a `Vec<T>`: **SoA** (structure of arrays) *across
entities*, but **AoS** (array of structures) *within* a component — whole structs
back to back. That is the right default and what every mainstream archetype ECS
does. It leaves the *field* level on the table: a loop touching one field of a fat
component strides over all the others, wasting cache lines and defeating SIMD
(one instruction over several values). A compute-heavy, all-`f32` component can
opt into a **field-split** column, where each field is its own contiguous stream,
read through the `Soa<T>` term by value. The trade-offs, the measured wins and why
the layout is chosen per component are covered in [AGDF](./agdf.md).

## Maintenance is a service, not an agent

Migrations leave orphan rows behind. Reclaiming them is **`EcsMaintenance`**'s
job: a runtime resource the `ecs_maintenance` DataSystem ticks in the
`Maintenance` phase, at the end of the frame, after the families ran. Each tick it
moves up to 1,024 rows of the [zones](#zones) that outgrew the page they share, or shrank
under what a page of their own takes. It then compacts up to 10 dirty pages — pages a
migration left an orphan in — and the rest wait for the next frame, queries skipping
their orphans meanwhile. The same system
frees the row ticks no observer needs any more. A drained page's slot is reused
rather than growing the page list; a page's slot is never removed, since entity
locations name pages by slot. A reused slot carries its predecessor's
[order version](./change-detection.md#stickers-on-the-rows) on, one step
further, so a reader remembering "slot 4, order 7" never finds that pair again
on a page holding other entities.

Maintenance is deliberately *not* an [agent](./agents-and-lanes.md). An agent
exists to choose between levels of work under a budget; maintenance has nothing to
choose, it does the same bounded work every frame. So it is a direct data-layer
operation, registered as a `DataSystem` with the role `Upkeep`. Knowing where that
line falls — subsystems that choose are families of lanes, fixed operations are
services and systems — is the most useful distinction for reading the data layer.
The same line puts the GPU's half of the cleanup, freeing the meshes and materials
no entity uses, in a service: see [Residency](./residency.md#eviction).

## Under the hood

**Notation.** An entity is a pair *(i, g)*: an index and a generation. The store
holds, per index, the current generation *G(i)* and, per domain *d*, a location
*L(i, d) = (p, r)*: page *p*, row *r*.

**Stale handles.** A lookup of *(i, g)* succeeds only if *g = G(i)*. Despawning
*i* increments *G(i)* before the slot is reused, so every handle taken before the
despawn fails its lookups for as long as the generation does not wrap.

**One row per domain.** Every page *p* has a domain *D(p)*, and every key of its
signature is a component of *D(p)*. *Invariant:* if *L(i, d) = (p, r)*, then
*D(p) = d*. So two domains never name one row, and an entity has at most one row per
domain, |rows| = |{*d* : *i* has a component of *d*}|. A declared component moved from
*d* to *d′* leaves pages of *d* that still name it: their rows are all orphans, and a
row of the same signature in *d′* goes to another page.

**Markers.** Let *S(p)* be the signature of page *p*, whose keys all hold data, and
*M(p, r)* the set of markers whose bit is set in row *r*. Row *r* holds the component
*k* when *k ∈ S(p) ∪ M(p, r)*, and the set of an entity's components is the union of
those of its live rows. Putting a marker on, or taking it off, changes *M(p, r)* alone:
*L*, *S* and the order of *p* stay, so no other row is touched and no orphan is made.
A row that moves from *(p, r)* to *(q, s)* gives *M(q, s) = M(p, r)*.

**Zones.** Let *z(e)* be the zone of entity *e*, or ∅ for the game's, and *g(p)* the group
of page *p*: the game's, shared, or one zone's own. *Invariant:* a live row of *e* on *p*
has *g(p)* the game's if and only if *z(e)* = ∅, and *g(p) = own(ζ)* only if *z(e) = ζ*.
Write *n(S, ζ)* for the number of live rows zone *ζ* has of signature *S*, on both its
sorts of page, and *T* = 128. Once maintenance has nothing left to move, a pair *(S, ζ)*
with *n ≥ T* has its own page, one with *n < T/4* has none, and one between keeps what it
had. That gap is what stops a zone hovering around *T* from moving back and forth: between
two moves of a pair, at least 3*T*/4 of its rows came or went.

*Bound.* At rest, a world of *s* signatures and *R* live rows has at most 2*s* + 4*R/T*
pages in use, however many zones it holds. *Proof.* Each signature has at most one page of
the game's and one shared. A pair with its own page has at least *T/4* rows, and the pairs
share no row, so there are at most 4*R/T* of them. ∎

**Orphans.** A row *r* of page *p*, naming entity *(i, g)*, is **live** when that
entity is alive and *L(i, D(p)) = (p, r)*, and an orphan otherwise. Every query yields
live rows only, so each matching entity appears exactly once. Compaction removes
exactly the orphans of a dirty page, by swap-remove, and raises the epoch of *D(p)*
when it removed one.

- Liveness is checked with the generation, so a row whose owner died or whose
  index was recycled is an orphan.
- A swap-remove moves the page's last row into the hole. Compaction then
  repoints the moved row's entity, if its location in *D(p)* named the last row —
  matched by row, not by entity, since an entity that left a page and came back
  has both an orphan and a live row there under one id.
- A moved row whose owner is dead has no location to repoint; it is an orphan
  still, removed by a later step.
- Pages are compacted in the order they gained their first orphan.
- A despawn removes the entity's row in each of its domains, and no other.

**Clean pages.** A page remembers whether it gained an orphan since it was last
compacted. *Invariant:* in a page that did not, every row is live. A spawn adds a
live row; a despawn removes one by swap-remove, repointing the row it moves; a
migration adds a live row to its destination and marks its source; compaction clears
the mark once every orphan is gone. A query walks such a page without looking up
whose row each one is.

**Transversal plans.** Let a query name components in domains *D₁ … Dₖ* (*k* ≥ 2),
and let *Pᵢ* be the pages whose signature holds its data components of *Dᵢ* and none it
excludes, and where some row holds each of its markers. Let *n(p)* be the number of rows
of *p*, or of those holding the rarest of these markers if that is fewer. The driver is
the *Dᵢ* that minimises *Σ n(p)* over *p ∈ Pᵢ*, the lowest
domain index winning a tie. An entity the query yields has, in every *Dᵢ*, its live
row in a page of *Pᵢ*, so whichever drives, the same entities come out; only the
rows walked, and the order, depend on it. The iteration applies no page filter for the
other domains: each term is read through the entity's live location in its own.

**Shared columns.** A [photo of the world](./saves.md#a-photo-of-the-world) shares its
columns with it. A column is written only by its one holder: a world that shares one
copies it first, then writes its own. Queries and lookups read either kind alike, and a
world that was never photographed never copies.

**Checked under Miri.** Two suites pin what the type system cannot: a write
through `query_mut` never goes through a pointer derived from a read-only one
(`khora-data/src/ecs/tests/query_mut_writes.rs`), and items of one query held at once never
alias (`query_mut_aliasing.rs` beside it). They run under Miri, the Rust
interpreter that detects undefined behaviour, by hand:
`cargo +nightly miri test -p khora-data --lib query_mut`. `cargo gate` does not
run them.

**Costs.** Adding a component to an entity copies one row of one domain: O(*c*), *c*
the number of components of that domain the entity holds, independent of the world's
size. A [marker](#markers) costs O(1), one bit, whatever the entity holds; the page keeps
an eighth of a byte per row for it. A query naming a marker walks the rows of the pages
holding one, and tests a bit per row. A spawn writes one row per domain of its bundle: over two domains it costs
about a sixth more than in one, and every later change of the entity is cheaper for
it, moving one domain's components only. An entity's row in a domain is one read of
a fixed table; a column lookup is one hash-map probe on a key that is already a
hash. A query of *k* terms makes *k* lookups on each page it enters, none per row: *r* rows
on *q* pages cost O(*r* + *k*·*q*). Joined with another domain, a term looks its
column up again only when the entity's page there is not the one it read last. Setting up a query visits the pages of its rarest component in each domain it
names. Taking a zone out costs one step per entity, plus a copy of each of its rows on a shared
page: fewer than *T* per signature once at rest. The rows on its own pages are not
touched. Maintenance does at most 10 page compactions per frame, so a burst of *N*
dirtied pages is cleared within ⌈*N* / 10⌉ frames.

**The epoch contract.** For a domain *d*, write *E_d(t)* for its epoch read at
time *t*. If *E_d(t₁) = E_d(t₂)* then no value of *d* was written, no marker of
*d* put on or taken off, and no row of a page of *d* moved between *t₁* and *t₂*. The converse does not hold. The proof, and
the finer per-row ticks, are in
[Under the hood: change detection](./change-detection-formal.md).

## Next steps

- [How-to: add a component](../how-to/add-a-component.md) — define, tag with a
  domain, and register a component.
- [Knowing what changed](./change-detection.md) — per-row ticks and `Changed<T>`.
- [AGDF](./agdf.md) — the field-split substrate and Flow view caching on top of
  this storage.
- [Agents and Lanes](./agents-and-lanes.md) — what consumes the Views the data
  layer projects.
- [Glossary](../reference/glossary.md) — CRPECS, SemanticDomain, change epoch,
  page.
