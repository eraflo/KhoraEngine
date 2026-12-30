# Assets and the VFS

<p class="kp-lede">A library does not find a book by the shelf it sits on today: shelves get rearranged. It finds it by its catalogue number, and the catalogue says where the book is. Khora finds a game's files — meshes, textures, fonts, sounds — the same way: each has a number that never changes, and a catalogue says where its bytes are, whether on the disk while you make the game or packed into one file when you ship it.</p>

This page explains why assets are addressed by a stable identity, how an identity
becomes a decoded asset, and how the same path serves loose files in development
and a packed archive in a shipped game. For the steps to reference and load an
asset, see [How-to: load assets](../how-to/load-assets.md); for how a decoded asset
then reaches the graphics card, [Residency](./residency.md).

---

## Identity, not paths

An asset is addressed by an **`AssetUUID`** — a 128-bit identifier — not by its
path. Paths change when files are renamed and moved; a reference must not break
when they do. So game code and scenes carry the uuid, and the **virtual file
system** (VFS) resolves it to wherever the bytes live.

By default the uuid is derived from the asset's path relative to the project's
`assets/` folder, written with forward slashes on every system
(`AssetUUID::new_v5("textures/wood.png")`, a version-5 UUID). The path is only the
*default* seed: the moment an asset is renamed or moved in the editor, its uuid is
**frozen** in the project's identity registry (`<project>/.khora/asset-registry.ron`),
so every reference survives the move. Development and a shipped game resolve
through the same registry, so a uuid is the same in both. See
[File formats — asset identity registry](../reference/formats.md#asset-identity-registry).

A **part of another asset** — a mesh, material, texture or scene inside a glTF
file — has a uuid of its own, derived from its container's uuid and its name
inside it (`AssetUUID::sub_asset`). A renamed glTF keeps its frozen uuid, and with
it every part's.

## The pipeline

The VFS's table is the **asset index** (`AssetIndex`): for each uuid, its
**metadata** (`AssetMetadata`) — its **kind** (`AssetKind`, from its extension), where
its bytes are (`AssetSource`), its direct dependencies and its tags. A kind is a
registered name, the one word the index, Ergon and the editor share: `mesh`,
`material`, `texture`, `sound`, `font`, `stamp`, `scene`, `shader`, `script`. A
game adds one with `register_asset_kind!`
([How-to: add an asset kind](../how-to/add-an-asset-kind.md)). A file of no kind is not indexed: a
README, or a glTF's `.bin`, which is its glTF's **external file**, read by the
glTF itself. Its bytes are in one of three places:

| `AssetSource` | Where |
|---|---|
| `Path` | a loose file, in development |
| `Packed` | a span of `data.pack` in a shipped game: offset, size, uncompressed size, compression (none or LZ4) |
| `Sub` | inside another asset: the container's uuid and the part's name |

From a uuid to a decoded asset is one short chain:

<figure class="kp-steps">
<div class="kp-figure-frame">

{{#include ../images/data/asset-path.svg}}

</div>
<ol class="kp-steps-text">
<li><strong>The index.</strong> The uuid is looked up: its type and where its bytes are. No file is opened.</li>
<li><strong>The I/O.</strong> An <code>AssetIo</code> backend reads the raw bytes: <code>FileLoader</code> from the assets folder, <code>PackLoader</code> from the pack. A part of another asset is read from its container.</li>
<li><strong>The reader.</strong> The bytes are checked before any decoder sees them: a pack entry against the signed manifest's hash, any file against its type's size cap and its decoder's recognition of its first bytes. A refused file is never decoded.</li>
<li><strong>The decoder.</strong> The decoder registered under the type's name turns the bytes into a typed asset, within its limits; a decoder that panics is caught.</li>
<li><strong>The service.</strong> The asset lands in the engine's asset store under its uuid and an <code>AssetHandle</code> is handed back.</li>
<li><strong>Two ways in.</strong> <code>load</code> does it all on the calling thread; <code>request</code> files it to the <code>loading</code> family, off the frame.</li>
</ol>
</figure>

The **`AssetService`** (`khora-io/src/asset/asset_service/`) is the front of that
chain. It holds the index, the decoders and the I/O backend. Its cache is the
engine's **asset store** (`AssetStore`): a decoded value lands there and nowhere
else, and the service keeps only which copies it decoded and whose files have not
changed since. A copy the store holds that this service did not decode (the last
good copy of a changed file, or a copy from the project open before) is decoded
again before it is served as ready. An **`AssetHandle<T>`** is a shared pointer to
one decoded copy: cloning it is cheap, and many entities sharing a mesh share one
copy in memory.

- **`load::<A>(&uuid)`** reads and decodes on the calling thread, stores, and
  returns the handle — or the stored one if the asset is already loaded. It
  returns an error when the uuid is not indexed, its bytes cannot be read, or
  they do not decode as `A`.
- **`request::<A>(&uuid)`** returns the stored copy at once if there is one
  (`Requested::Ready`); otherwise it files the decode and answers
  `Requested::Pending` until it lands, or `Requested::Failed` once its last decode
  as `A` failed and no asset changed since. **`request_named`** does the same for
  an asset named by its uuid and kind (`NamedAsset`), with no Rust type at hand:
  the kind's `AssetValueRegistration` says which type its values have and how one
  goes into the store. The **`loading` family** decodes what was
  filed, away from the frame, and the `asset_intake` DataSystem takes the results
  in at the next frame boundary.

The engine's own systems only request: the asset resolver (below) files what it
lacks and stores it on a later frame, so no frame waits for the disk.

Loading is a **service**, and decoding is a **family**. The service has nothing
to choose: an asset is in the store or it is not. The decoding work, though, is
done by the `loading` family's lane, which runs under the budget like every other
family (see [Agents and Lanes](./agents-and-lanes.md)), so a burst of decodes
competes for the frame instead of stealing it.

The `loading` family does more than load assets: project indexes, scene loads, stamps
to follow, script compiles and [game saves](./saves.md#saving-while-the-game-runs) go through it too. Each is a **kind of work** registered for the
family (`IndexWork`, `SceneWork`, `FollowWork`, `CompileWork`, `SaveWork`, `DecodeWork`, and, registered
by the render domain, `GpuCopyWork`, which writes a mesh to the GPU, see
[Residency](./residency.md#copies-made-off-the-frame)), with its own
requests, its own loader and its own price per unit; its lanes do whatever kinds
are registered, so a new kind changes neither. Its two lanes differ in how much one run
takes (the levels are listed in
[Families and levels](./families-and-levels.md#the-families-the-engine-ships)):

- **rush** loads everything filed, in one run, whatever it costs;
- **paced** loads what the time it is lent covers, and always at least one unit
  — one project index, one scene load, one script root, one game save, one asset decode: the
  project indexes first, then the scenes, the script roots, the saves and the assets, each
  kind in the order it was filed. The rest waits for the next run. Lent no
  budget, it takes everything, as rush does.

The decoder set grows by registration: a new format is a decoder registered
under a type name, not a change to the chain (see
[How-to: add an asset decoder](../how-to/add-an-asset-decoder.md)). The same holds
for the I/O: another source is another `AssetIo` behind the same index and
decoders.

## From reference to copy

An entity holds one thing for each asset it uses: its **reference**, the
component that names it. There is one reference type, `AssetRef<A>`, for every
**kind** of asset `A`: an entity's mesh is an `AssetRef<Mesh>`, its material an
`AssetRef<Box<dyn Material>>`, each saved under that name. The loaded copy lives
in the **asset store** (`AssetStore`, one `Assets<T>` table per type) and the
GPU copy in its [residency](./residency.md)'s table, both under the reference's
uuid. Nothing else is attached to the entity: remove the reference and the
entity names nothing, and draws nothing.

A kind is a Rust type implementing the `Asset` trait (`khora_core::asset`): its
`KIND` (the registered name, `mesh`, `material`…), its `LocalSource` (the value
a reference can carry itself) and its `dependencies` (the assets it cannot be
made without: a material lists its textures). A reference has three forms, and
each names one uuid:

- `AssetRef::Asset(uuid)` names a file of the project by its own uuid;
- `AssetRef::Local(source)` carries the value itself, named by its content: a
  procedural mesh (`ProceduralMesh`, a primitive and its parameters) or an
  inline material (`InlineMaterial`, whose uuid hashes the material's type and
  every field, `Material::hash_content`). Two equal primitives, or two equal
  materials, share one copy. These uuids are never saved: they are computed
  again on load and on every edit. A kind no reference can carry (a texture, a
  font, a sound, a stamp) has `NoLocalSource`, and a file naming a local form
  of it is refused;
- `AssetRef::Made(uuid)` names a value built in code by the store's entry it
  was put in. No file holds it, so a scene leaves it out and reports it not
  saved, and a load drops one it reads.

**The resolver.** The **`asset_resolver`** DataSystem, at `PreExtract`, reads
only the rows of references written since its last run: a world observes every
component that holds references, and a component a script declares with a field
naming an asset from its declaration on (see
[Change detection](./change-detection.md)). A frame where no reference changed
costs it no row. Each asset a row names comes with the form it is named in:

- a local source is built into the store under its uuid as the row is read (a
  procedural mesh generated, an inline material copied), unless the store holds
  that copy already. It is built from its saved form, the bytes a save writes,
  so what is built and what is saved agree; two rows carrying one content build
  one copy. A source nothing can be built from is refused before anything is
  allocated (a sphere of 65,536 segments, a radius of 0): the entity draws
  nothing, the scene loads with its value kept, and the problem is shown on the
  field (see [Add a component](../how-to/add-a-component.md));
- an asset is requested from the `AssetService`. One the service decoded is
  in the store already; one being decoded lands in the store at a frame boundary, through the
  `asset_intake`, with no reference read again;
- a value made in code needs nothing; one the store does not hold draws nothing.
  Nothing can read it again (it has no file), so it is never asked for: it is
  reported once, a warning in the problems (`ProblemSource::References`), which
  leaves once the value is stored again or nothing names it.

So changing a reference — another mesh, a material's colour edited in the
inspector — changes its uuid, and its new copy lands in the store under the new
uuid, where its residency makes the GPU copy. A copy the store already holds is
not stored again: two entities naming one asset share one copy, on the CPU and
on the GPU.

**What a value names follows it.** Each frame the resolver also reads what
arrived in the store of every kind: a value that lands or is replaced — built by
the resolver, decoded, or reloaded — has the assets it names (its
`dependencies`: a material's textures) asked for in turn.

**What waits.** The resolver keeps no list of what it asked for. When something
may leave a named asset without its copy — a file of the project changed, the
index replaced, a service swapped in, a decode turned down, or the resolver
fallen behind the store's arrivals — the service asks for a **reconcile**, and the
resolver reads once everything named: every row of every holder, every resource,
every declared field, and what the stored copies of those name in turn. A value
the store holds that nothing names is no root: what it names is not asked through
it. Each asset is asked for again; one the store holds is ready at once, one still
decoding is not filed twice. A **copy gone** from the store is asked for again
only while something still names it, in the form naming it (a file decoded, a
local source built, a value made in code reported missing); one the eviction
freed because nothing names it stays gone. A **failed decode** is logged once,
as a warning, and is not filed again until its own file, or a file it reads,
changes, or the index is replaced; that change asks for a reconcile, and the asset
is filed again with the reference unchanged. There is no fallback asset. An asset
whose copy left the store because its file was deleted comes back the same way,
with its file.

A UI text's font, a UI image's texture and an audio source's sound are
references like any other (`Option<AssetRef<…>>` fields): resolved by the same
system into the store, where their readers look them up by uuid. The text
systems follow the font store's arrivals, so a font that lands, is replaced or
goes shapes its texts again; the audio flow folds the sound store's writes
(`Assets::writes`) into its cache key, so a sound that lands is heard.

### References held by fields

A reference need not be a component of its own: a field of a component can hold
one, or several (`Option<AssetRef<CpuTexture>>`, `Vec<AssetRef<Font>>`). What a
value names is read through one trait, `AssetReferences` (`khora_data::assets`):
`references` lists each asset as a `NamedAsset`, its uuid, its kind and the form
naming it (`ReferenceForm`: `Asset`, `Local` or `Made`), a local source by the
uuid of its content. A value names what its **saved form** names:
every `Serialize` type implements the trait by walking its serialized form with a
serializer that writes nothing, the path a save writes it by, so what is listed
and what is saved agree by construction. However a reference is held (a struct
of your own, an enum, a list, a map, a tuple with a value of any type, a
copy-on-write list), it is met where a save meets it, and a value that holds none
names nothing. A component holding an internally tagged or untagged enum, or a
flattened field, is refused when the engine boots (see
[Serialization](./serialization.md#shapes-a-saved-value-cannot-hold)). The walk allocates nothing and writes
nothing: a reference hands its uuid alone. The resolver's walk
(`references_building`) is the same, and also builds into the store the local
source a reference carries that the store lacks, from the reference's saved
form, through its kind's `LocalSourceRegistration`. A component's serde form is
its mirror's (see [The ECS](./ecs.md)), so a field tagged `#[component(skip)]`,
never saved, names nothing. Whether a value holds one made in code is never
asked of it: a save hears of it as it writes the value (see
[Serialization](./serialization.md)).

Every component a derive saves, and every holder of references the engine
registers by hand, is listed once as an `AssetReferenceRegistration` (through
`inventory`): its name and how its references are read, a `ReferenceScan`. A
component's scan reads the rows of it written since a tick (every row since
`Tick(0)`), in place when the row is stored whole. Which components are **holders** comes from their traced schema,
computed once: a component whose saved form can name an asset, at any depth, is
one (`ComponentRegistration::names_assets`); `AssetReferenceRegistration::holders`
lists them with every resource. A resource's scan reads the runtime's copy of
it: the `EnvironmentMap`, which names the sky's texture, registers one. A test
over every registration checks that each component naming assets is a holder,
which catches a component registered by hand without its registration. A
component a script declares has no Rust type to scan: `declared_references`
reads every declared field an asset can sit in: one typed with an asset kind at
any depth of optionals, arrays and structs (`Stamp?`, `Sound[]`,
`Loot{icon:Texture?}`), and one whose shape is not written (`any`, a struct read
without its fields, an untyped field). A script value holding an asset says
what it names: its uuid, its kind and its form (`ScriptAsset`, twenty bytes), so
each is named as itself, and a value made in code stays made wherever a script
carries it. A `null` names nothing. `declared_references_changed` reads only the
rows written since a tick.

A reference field is saved in the forms the component `AssetRef<A>` is saved in
(see [Serialization](./serialization.md#how-components-serialize)), and a
reference to a value made in code is session-only wherever it sits, in a field or
in a struct of a field: a scene leaves its component out and reports it not
saved.

## Dev and packed are the same path

In development, assets are loose files under the project's `assets/` folder. The
index is built by scanning that folder, off the frame: a game started from loose
files starts with an empty service, and the indexed one replaces it at a frame
boundary once the scan is done.

The editor's *Build Game* concatenates every asset into **`data.pack`**, writes
the index as **`index.bin`** with each source rewritten from a path to a span of
the pack, and seals both with a signed **`manifest.bin`** of their hashes. A
shipped game opens the pack only if the manifest's signature verifies with the
key stamped into its binary, and checks every entry it reads against the
manifest's hash (see [Trust — signed packs](./trust.md#signed-packs)). A stamped
binary refuses loose assets beside it.

Above the I/O, nothing knows which mode is in use: the same index type, the same
reader, the same decoders, the same handles. Because the uuids come from the
same paths and the same registry, a handle made in development names the same
asset in the shipped game.

## Textures: a layout, not a colour

The same picture can be two things: a photo of wood, whose values are colours
for the eye, or a normal map, whose values are directions. The first is stored
in **sRGB** — a colour space that spends more of its values on dark shades —
and must be converted to linear values before lighting; the second is already
linear, and converting it would bend every normal.

So the texture decoder says only how the pixels are laid out, never what they
mean:

- an 8-bit image (PNG, JPEG, …) decodes to `Rgba8Unorm`;
- a floating-point image (Radiance `.hdr`, OpenEXR) keeps its high dynamic range
  and decodes to `Rgba16Float` — half floats, which every graphics backend can
  filter, where 32-bit float filtering is optional.

What the values mean is decided by the slot that reads the texture
(`TextureColorSpace`, when the material is uploaded): base colour, emissive and
specular colour are sRGB; metallic-roughness, normal, occlusion and specular
strength are linear. Only an 8-bit layout has both variants, so only it switches
(`TextureFormat::with_color_space`); a float texture is linear whatever the slot
asks. One PNG can be an sRGB albedo in one material and a linear mask in
another.

## glTF files

A glTF file (`.gltf`, `.glb`) is a whole small scene: nodes placed in a tree,
meshes, materials, images. The engine reads it two ways.

**As one mesh.** Its own uuid decodes to one `Mesh`: every primitive its default
scene shows (else its first scene; a file with no scene shows each mesh once),
placed by its nodes, merged into one vertex and index list. That is what
an `AssetRef::<Mesh>::Asset` of the file draws.

**As its parts.** Each piece is also an asset of its own, a **sub-asset**, named
by a **label** inside the file and given the uuid
`AssetUUID::sub_asset(file's uuid, label)`. The parts are listed from the file's
JSON alone, when the index is built, without reading a buffer or an image:

| Label | Asset |
|---|---|
| `scene` | the default scene (else the first) — a stamp |
| `scene{i}` | scene *i* — a stamp |
| `mesh{m}/prim{p}` | primitive *p* of mesh *m*, in the mesh's own space |
| `material{i}` | material *i*, as a `StandardMaterial` |
| `material_default` | glTF's default material, for primitives without one — listed only when one uses it |
| `texture{i}` | the image of texture *i* |

Labels follow the file's order, like the glTF indices they come from. A file is
opened once and kept, shared by every part extracted from it, until it changes.

**A scene is a stamp.** Placed in a level, a glTF scene is an
[imprint](./stamps.md): one entity per node, each showing its
primitives' mesh and material parts, the level keeping the link and the
designer's overrides. An override is kept against the member it was made on, so
a member's identity must survive a re-export. It comes from the node's **path of
names** from the scene's root — `Body[0]/Wheel[1]` — not from its index: an
exporter reorders nodes freely, while renaming one is the author's act.

- A segment is the node's name, with `\`, `/`, `[`, `]` and `#` escaped, and its
  ordinal among the earlier siblings of that name: `Wheel[0]`, then `Wheel[1]`,
  so adding a second `Wheel` leaves the first one's key alone.
- An unnamed node is `#i`, its place among its siblings.
- A mesh's primitives past the first are child entities, `#prim{p}`; no escaped
  name starts with `#`.
- A member's key is derived from its parent's key and its own segment, so a
  deep tree costs its size, not its size times its depth.

An override whose node was renamed no longer finds its member: the load reports
it as `RemovedFromScene`, rather than handing it to another node.

**The files beside it.** A glTF's buffers and images are embedded (in a `.glb`'s
binary chunk), written into a base64 `data:` URI, or stored in files beside it.
A file is named by a URI relative to the glTF's own folder, so an export
(`ship.gltf` beside `ship.bin`) works wherever it sits under `assets/`. A URI is
percent-decoded first; one that is absolute, names a scheme other than `data:`,
or climbs past the assets root with `..` is refused. The file is then read
through the [guard](./trust.md#the-guard), at the project's trust; in a shipped
game it is read from the pack.

**What a glTF may ask for.** A glTF is untrusted input: a few bytes of JSON can
describe gigabytes. Before anything is imported, every accessor and image is
checked — its type fits the attribute naming it, its bytes lie inside its buffer,
its sparse indices increase — and the node tree must be disjoint trees: a node
reached twice fails the decode. One decoded mesh holds at most 2²⁴ vertices in
a trusted project (2²² restricted), a mesh placed under many nodes counting
once per placement; an accessor with no buffer behind it describes at most a
sixteenth of that.

## Dependency tracking

An asset's metadata records its **direct dependencies** — the uuids of the other
assets it references — so a loader can fetch them without decoding the asset
first. They are read while the index is built, by the **dependency reader** of
the kind's decoder registration (`DecoderRegistration::dependencies_of`): the
decoder that knows a format also knows what its files name. A kind whose
registration has no reader names nothing, and its files are never opened by the
index: a texture or a sound costs one look at its size.

Two kinds have a reader:

- a **material** (`.kmat`) records the textures its slots name — base colour,
  metallic-roughness, normal, emissive, occlusion, specular, specular colour —
  copied from the uuids the material stores;
- a **script** (`.erg`) records the modules it `import`s. An import is written
  from the project's script folder, whatever folder the importing file sits in,
  so `import "combat/damage.erg"` means `scripts/combat/damage.erg` everywhere.
  The import is read in normal form, as the compiler reads it
  (`./combat/damage.erg` is `combat/damage.erg`); one the compiler refuses, such
  as a path leaving the script folder, is no dependency, nor is a module the
  engine serves from memory (`engine/components.erg`, `engine/events.erg`).

A dependency named by a path, like an import, is given the uuid the index gives
the file at that path: the builder hands the extractor the resolution it uses for
its own entries, through the identity registry. A script importing a renamed
module therefore depends on the module's frozen uuid, and one importing a new
file at a renamed asset's old path depends on that file's derived uuid — the
same in development and in a pack. A material's textures need no resolving: the
material stores their uuids.

The list is deduplicated and sorted, so the index is the same bytes from run to
run. The other types return an empty list — scenes, stamps and meshes among
them. A scene holding [imprints](./stamps.md) keeps each as a link to
the stamp's uuid, and that link is **not** recorded as a dependency: the
serialization service reads each stamp when it expands the scene, but the index
cannot tell which scenes use a stamp. Adding an extractor is one match arm. To
keep the scan fast, bytes are read only for a type that has an extractor:
textures and sounds are never opened.

## When an asset changes

Save a texture in your paint program while the game runs in the editor, and the
wall wearing it changes on screen a moment later. Nothing else stops: the wall
keeps its old picture until the new one is ready, and keeps it for good if the
new file turns out to be broken. This is **hot reload**.

<figure class="kp-steps">
<div class="kp-figure-frame">

{{#include ../images/data/hot-reload.svg}}

</div>
<ol class="kp-steps-text">
<li><strong>A file is saved.</strong> The watcher hears the change and passes it on, if the folder's budget of changes for this second is not spent.</li>
<li><strong>Invalidated.</strong> The asset service stops serving as ready its copy of the file, of every part it served, and of every container that read the file beside its own, and announces each on its change stream. The store keeps those copies: they are the last good ones.</li>
<li><strong>Asked for again.</strong> At <code>PreExtract</code>, <code>asset_reload</code> takes the announced changes and requests a fresh copy of each one the asset store holds and something names. The decode runs off the frame; meanwhile the last good copy keeps serving.</li>
<li><strong>The new copy lands.</strong> It replaces the old one in the store under the same uuid, which every entity naming it reads. The residency reads that arrival and makes the GPU copy again; the one made from the old copy is retired.</li>
<li><strong>Or it does not decode.</strong> The file was caught half-written: the last good copy stays, and is kept until the file changes again.</li>
</ol>
</figure>

**Hearing the change.** While a project is open in the editor, its `assets/`
folder is watched (`AssetWatcher`). One save often fires several identical
events in a row; they collapse into one. A modified file is invalidated; a file
created or removed — a rename is both — makes the project indexed again, and so
does a change to a file that holds parts (a glTF may have gained or lost some).

A change can be lost on its way. Whatever the cause, a **rescan** stands for what
was lost: every indexed file is invalidated and the folder is indexed again. The
engine's script and shader pumps read the same watch, and recompile or reapply
everything of a rescanned folder (below). A change is lost in one of three ways:

- **The system loses it.** Windows, Linux and macOS each keep a bounded number
  of changes for a listener that is busy, and say so when they lost some.
- **The folder's budget drops it.** A folder lets through at most **512 change
  events a second**; a branch switch or a project-wide reformat can send more. A
  tool that expects more, or fewer, builds its watch with
  `AssetWatch::with_events_per_second`.
- **A reader comes too late.** The watch keeps the last 4 096 changes. A reader
  that polls after some it had not read have left gets a rescan of its own; the
  readers that kept up do not.

In the first two cases the rescan comes once a second has passed without a loss,
so one flood is one rescan. The folder is watched again just before it: Linux
watches folder by folder, and one whose creation was lost has no watch yet. In
the third case the rescan comes with the late reader's next poll.

**Invalidating.** `AssetService::invalidate` stops serving the stored copy as
ready, leaves it in the store as the last good copy, and **announces** the
change; handles already out keep the old value. Invalidation
spreads:

- to every part the file served (a glTF's meshes, materials, textures), even
  one a new index no longer lists, since the engine may still hold its copy;
- to every container that read the file beside its own — a glTF and its `.bin`
  — and from there to that container's parts, and so on.

A container names the files it read by path, and a path is matched by the uuid
it resolves to, so a change to a renamed asset never reaches a container reading
the new file at its old path. A file the editor saw change, or released from the
[quarantine](./trust.md), resolves through the identity registry
(`AssetService::invalidate_through`): one made since the last reindex reaches
the containers reading it. An asset invalidated by uuid alone resolves through
the index (`AssetIndex::uuid_at`). A decode already running for a changed file
is of its old bytes: its result is never installed.

Announcements wait on a **change stream** of 4 096 entries. One past that pushes
out the oldest, and the announcements lost cannot be told apart: the next reload
then treats every asset the service ever served as changed, with a warning.
Reloading too much costs time; missing a change would leave a stale copy on
screen.

**Reloading.** The **`asset_reload`** DataSystem, early in `PreExtract`, takes
the announced changes and, for every kind of asset — the engine's and any a game
registers — requests a fresh copy of each changed asset the asset store holds and
something **names**: a reference in a component, a resource or a script-declared
field, or an asset such a reference names in turn (a named material's textures).
It visits no entity: one decode per asset, however many entities name it:

- until the new copy lands, the **last good copy** keeps serving — and a
  reference resolved meanwhile is served it too, so a new entity shows what the
  others show; an asset still decoding is looked at again on the next frame;
- once it lands, it replaces the old one in the store under the same uuid. The
  reload touches no GPU copy: the store records the
  replacement as an arrival, and the residencies make the GPU copy again, and
  every material naming a changed texture, and retire the old ones (see
  [Residency](./residency.md#how-a-residency-is-fed)); a changed font lays its
  texts out anew;
- a file that no longer decodes — caught mid-write — keeps the last good copy,
  in the service too, until it changes again;
- an asset gone from the index, or a part its container no longer holds, is
  dropped from the store; the references naming it stay, and draw nothing
  until it is back;
- a changed asset the store does not hold, or holds but nothing names, is not
  decoded by the reload: the resolver decodes it afresh when a reference names
  it again;
- a stored material naming a changed texture the store lacks has that texture
  asked for again.

When a project is replaced by another, every asset the old one served is
announced, and none of its copies is ever kept as a last good copy of the new
project's asset.

**Scripts and shaders** are not reloaded as assets. A changed `.erg` under
`assets/scripts/` is compiled again off the frame, together with **every module
that imports it**, directly or through others: editing a module changes what its
importers compile to. The importers are found by reading the files' `import`
lines, never from the asset index — an `.erg` edited in place is not indexed
again, so the index would miss an `import` just added. A save that does not
compile replaces nothing. A changed `.wgsl` that names a module the engine's
shaders compose is a [shader overlay](./trust.md#shader-overlays).

## What stays in memory

One rule frees every copy, whoever holds it: a copy is kept while it is
**wanted**, and one nothing wants is freed once it has slept long enough (see
[Residency — dormant copies](./residency.md#dormant-copies)). The holders are
three:

- **the device** — a copy a residency made (a GPU mesh, a texture, a glyph run's
  font) is wanted while its residency wants it: named, or depended on by another
  copy;
- **the store** — a decoded or built value (a `Mesh`, a material, a `CpuTexture`,
  a stamp) is wanted while something names it (a component, a resource, a
  script field, or a value they name in turn) or a device copy made
  from it is held, in flight or kept superseded. It falls asleep after its last
  device copy is freed, and leaves the store as a `Gone`;
- **the service** — what it counts served and current follows the store: a copy
  freed out of the store is forgotten at the next frame boundary, and decoded
  again from its file when something names it.

A copy something names can still give back its **bytes**: once every device copy
its residencies need is made and current, and no **CPU reader** reads its kind
(`CpuReaderRegistration`: picking reads meshes, the audio flow sounds, the
image-based lighting bake the environment map's texture, the unlit lane
materials), the store **sheds** it. The value leaves main memory, its generation
and what it names stay, so nothing made from it is made again. A residency that
needs a new copy later (another form, a dependency remade) asks it back
(`Restores`): a file's copy is decoded again and put back under its generation
while the file did not change, a local source is rebuilt from the reference
carrying it. Only a value read from a file or a local source at its present
generation is shed (`Rereadable`): a value made in code, or one the game stored
itself, keeps its bytes, since nothing would give them back as they were. See
[Read an asset on the CPU](../how-to/read-an-asset-on-the-cpu.md).

What is named is kept by page (`SharedNamedIndex`, a ledger of the store): each
reader (the eviction, the residencies, the resolver, the hot reload) refreshes it
as it reads, and a refresh reads again only the pages whose rows were added,
removed, moved or written since, every resource, and the values of the store
that changed. A quiet frame reads no page; the set is the one a full scan
(`NamedSet::scan`) would give.

A game keeps an asset across a gap where nothing names it (a level unloaded
before the next is spawned) with a **pin**: `GameWorld::pin(scope, &asset_ref)`
names what the reference names until `unpin(scope)`, whatever the entities name
(`AssetPins`, a ledger of the store, read as a root by the scan and the index).
Pin the next level's assets, despawn the current one, spawn the next, then unpin:
what the two levels share is never freed, read or made again. A pin keeps the
copies already made of what it names, a UI atlas copy included, but makes none a
residency reading only some holders would not make (`NamedBy`). Bytes shed once
uploaded are asked back as soon as a CPU reader wants them again. A reference pinned
whole keeps the local sources it carries (an inline material), so a shed value is
built again from the pin; a local pinned by its name alone keeps its bytes.

A copy nothing wants sleeps for at least two maintenance runs and 30 seconds of
real time before it goes, so a despawn undone, a level reloaded or an asset
swapped back finds it still there; an app sets its own times in
`EngineApp::provide` by inserting a `LivenessConfig` (`khora_sdk::LivenessConfig`).
No budget is read: the DCC lends memory to the
agents, never to the data layer, and a copy goes by its own age. A value made in
code (`add_asset`) that nothing names is freed the same way; named afterwards, it
is reported missing, never silently drawn as nothing.

## Under the hood

**Identity.** Write *key(p)* for the forward-slash form of a path *p* relative to
`assets/`, *R* for the identity registry (a map from keys to frozen uuids) and
*v5(N, b)* for the version-5 UUID of the bytes *b* in the namespace *N*. An
indexed file's uuid is

> *uuid(p)* = *R(key(p))* if the registry holds *key(p)*, else the first of
> *v5(N_asset, key(p))*, *v5(N_asset, key(p) ‖ NUL ‖ 1)*, *v5(N_asset, key(p) ‖ NUL ‖ 2)*, …
> that *R* gives no other key (the default, or a derived uuid),

and a part labelled *ℓ* of a container *c* has *v5(N_sub, bytes(c) ‖ ℓ)*. The two
namespaces are distinct constants, so a part's uuid never equals a path's.
*uuid* depends only on *key(p)* and *R*, never on the scan's order or the system
it runs on; the index sorts its entries by key, so the index of one folder and
one registry is the same on every run. A dependency on the path *q* is
*uuid(q)*, by the same function: for every indexed file *q*, an asset that names
*q* depends on exactly the uuid *q* is indexed under.

**The named index.** Write *P* for a world's pages, and for a page *p* its order
*ω(p)*, its row count *n(p)* and, for each column *k* of a component naming
assets, the summary tick *σ(p, k)*, the latest tick a row of *k* was written at.
A refresh keeps, for each page, *(ω, n, σ)* as it read it and what its live rows
named; it reads *p* again when one of them moved. A row added moves *n*; a row
removed, moved or left behind by a migration moves *ω* (a page slot reused moves
it too); a row written moves *σ*. So between two refreshes, a page none of which
moved holds the rows it held, with the values it held: what it names is what was
read. With *R* the roots (every page's names, every resource's, counted) and
*close(R, S)* the closure of *R* through the values of the store *S*, a refresh
leaves the index at

> *named* = *close(R, S)* = `NamedSet::scan`(world, runtime, *S*),

as it redoes the closure when a root is first counted or last uncounted, or when
a value it names landed, was replaced or went. A refresh costs
*O(|P| + Σ_{p moved} rows(p) + resources)*, the closure aside, which is redone
only on those changes. As every observer of the world, it reads a write made in a
later tick than its last refresh: the engine gives each system run its own tick.

**The request contract.** For one uuid and one type, `request` files at most one
decode while one is pending. Between two asset changes it answers `Failed` for a
uuid whose last decode failed, so a system resolving every frame does not retry a
broken file every frame; a change to that file, or to a file it reads, clears it,
and so does a replaced index.

**The watcher's budget.** Each watched folder holds a token bucket of capacity
*b* = 512, refilled at *b* tokens a second; an event passes when it takes a
token. Over any window of *s* seconds, at most *b* (1 + *s*) events pass. A
dropped event sets a mark, and so does a loss the system reports or an error of
the watch; the first poll at least one second after the last of them sends one
`Rescan` and clears the mark. So a flood of any size whose losses are never a
second apart costs at most *b* (1 + *s*) events and one rescan.

**No loss without a rescan.** The events let through and the rescans form one
stream, numbered from 0, of which the watch keeps the last 4 096: those from the
base *B* on. A reader holds the position *k* it has read up to. Its poll returns
the events from max(*k*, *B*) on, and, when

> *missed* = max(0, *B* − *k*) > 0,

one `Rescan` ahead of them; *k* then moves to the end. Both are computed under
one lock, so no event leaves between the count and the read.

*Proposition.* For each change the system reports, or reports as lost, a reader
that keeps polling gets the change itself, or a `Rescan` returned after it
happened.

*Proof.* A change reported either passes the budget and enters the stream, or
sets the mark. A change reported as lost sets the mark too. Once no loss has come
for a second, a poll watches the folder again, then turns the mark into a
`Rescan`, which enters the stream: a change in a subfolder nobody watched is
either before that rescan or heard. So
it is enough that nothing which entered the stream is missed in silence. An entry
at position *p* that the reader has not read has *p* ≥ *k*. At its next poll,
either *p* ≥ *B* and it is returned, or *p* < *B*, hence *B* > *k*, *missed* > 0,
and a `Rescan` is returned instead, later than the entry. ∎

Every reader handles a `Rescan` by reading the disk as it then is, so it sees the
state the lost change left. Three things fall outside the proposition: a change
the system loses without reporting it, a folder it refuses to watch, and a watch
that has ended because its folder was deleted. A deleted folder made again must
be watched again. On Linux, a file written into a folder just created, before the
watch reaches it, is such a silent loss: the folder is reported, not the file.
The readers look inside a folder that arrives, so only a file written after they
looked and before the watch is missed.

**No change missed.** Write *C* for the change stream (capacity 4 096, oldest
dropped first) and *L* for its lost flag. Every invalidation sends its uuid on
*C*, and sets *L* when the send pushed one out. `take_changes` returns the
drained stream, and, when *L* was set, every uuid the service ever served. So
the set returned always contains every asset invalidated since the last call
that the engine may hold a copy of.

**What a check guarantees.** A decoder receives only bytes that passed the
reader: within the size cap of their type at the project's trust, recognised by
the decoder's `sniff`, and — from a pack — hashing to the manifest's entry. The
formal statement of the guard is in [Trust — under the hood](./trust.md#under-the-hood).

## Next steps

- [How-to: load assets](../how-to/load-assets.md) — reference an asset from a
  component, and load one from code.
- [How-to: add an asset kind](../how-to/add-an-asset-kind.md) — a value type, its
  files and its references.
- [How-to: add an asset decoder](../how-to/add-an-asset-decoder.md) — register a
  decoder for a new format.
- [Residency](./residency.md) — how a decoded asset reaches the GPU, and leaves it.
- [Trust](./trust.md) — the guard every file is read through, and signed packs.
- [Serialization](./serialization.md) — scenes, which reference assets by uuid.
- [Glossary](../reference/glossary.md) — AssetUUID, VFS, decoder, service.
