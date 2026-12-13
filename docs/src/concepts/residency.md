# Residency

<p class="kp-lede">A picture in a book on a shelf is no use to a painter until it is on the easel in front of them. A game's assets are the same: a texture decoded in memory cannot be drawn until a copy of it sits on the graphics card. Residency is how Khora keeps that copy where it is used, makes it once, makes it again when the picture changes, and gives the space back when nothing shows it any more.</p>

This page explains what a residency is, which ones the engine has, when they run
in a frame, what they do with a device that says no, and how the copies they made
are released. For how an asset is found and decoded before it gets here, see
[Assets](./assets.md).

---

## What residency is

A device works on its own memory. A graphics processor (GPU) draws a mesh from
vertex buffers in its memory, and a UI image from a rectangle of a texture it
holds. The asset service gives the engine a **CPU copy** of each asset: a `Mesh`,
a `CpuTexture`. Something has to turn that copy into what the device uses, keep
the two in step while the game runs, and free the device's copy when it is no
longer needed.

A **residency** is that something, for one kind of asset on one kind of device. It
names three things:

- its **source**, the CPU asset it starts from (`Mesh`, `CpuTexture`);
- its **resident**, what it makes on the device: handles to buffers, or a
  rectangle of an atlas, cheap to copy;
- its **target**, what it makes it on for one frame: the device itself, or a
  pool on it such as the UI atlas.

The contract is the `Residency` trait (`khora-core/src/residency/mod.rs`):

```rust
pub trait Residency: Send + Sync + 'static {
    const NAME: &'static str;        // its DataSystem's name
    const DEVICE: DeviceClass;       // Cpu, Gpu, Npu or Other
    type Source: Asset;
    type Resident: Stored;
    type Form: Form;                 // `()` when a source has one copy
    type Target<'a>;

    fn target(runtime: &Runtime) -> Option<Self::Target<'_>>;
    fn make(source: &Self::Source, form: Self::Form, target: &mut Self::Target<'_>)
        -> Result<Self::Resident, ResidencyError>;
    fn derives(form: Self::Form, runtime: &Runtime) -> Option<Self::Form> { None }
    fn derive(base: &Self::Resident, form: Self::Form, target: &mut Self::Target<'_>)
        -> Result<Self::Resident, ResidencyError> { /* refused */ }
    fn needs(source: &Self::Source, out: &mut Vec<Needed>) { /* its dependencies, base form */ }
    fn release(resident: &Self::Resident, target: &mut Self::Target<'_>);
    fn reclaim(target: &mut Self::Target<'_>) -> bool { false }
}
```

A residency knows where it makes its copies (`target`, `None` while the runtime
has no such device), how to make one and how to give one back, in which
**forms** (below) and what each copy needs. It does not know
which copies it already made, nor when an asset changed: the **runner** does.

## The residencies the engine has

Four live in `khora-data/src/residency/`, all on the GPU:

| Residency | Source → resident | Target | Store |
|---|---|---|---|
| `image_on_gpu` (`ImageOnGpu`) | `CpuTexture` → `AtlasRect` | `AtlasTarget`: the device and the UI atlas | `Resident<ImageOnGpu>`, held by the `UiImageAtlas` resource |
| `gpu_mesh_sync` (`MeshOnGpu`) | `Mesh` → `GpuMesh` | the `GraphicsDevice` | `Assets<GpuMesh>` in the `AssetStore`, kept by the runner |
| `gpu_texture_sync` (`TextureOnGpu`) | `CpuTexture` → `GpuTexture`, in two forms | the `GraphicsDevice` | `Assets<GpuTexture>` in the `AssetStore`, kept by the runner |
| `gpu_material_sync` (`MaterialOnGpu`) | a material → `GpuMaterial` | `MaterialProjector`: the device, the pipeline system, the shared sampler, the store | `Assets<GpuMaterial>` in the `AssetStore`, kept by the runner |

- `image_on_gpu` places every image a `UiImage` names in the UI atlas, and is
  the one built entirely on the store described below.
- `gpu_mesh_sync` is run by the **runner** (below), which keeps its copies in
  the asset store, under each mesh's uuid, where the render lanes look them up
  by the uuid an entity's `AssetRef<Mesh>` names. A mesh shared by many entities is
  uploaded once.
- `gpu_texture_sync` makes what a material needs: a texture is uploaded once
  per form a material reads it in, each with its full **mip chain**, down to one
  pixel (`floor(log2(max(w, h))) + 1` levels), drawn on the GPU in its make: one
  render pass per level (`khora::pipelines::mip_downsample`), reading the level
  above with `textureLoad` and summing it with the weights of an exact box (two
  taps per even axis, three weighted ones per odd axis). The forms:
  - `Linear` (under the texture's uuid), data such as metallic-roughness: its
    levels average the raw values;
  - `Srgb`, colour: uploaded in the sRGB twin of its format, read and written
    through sRGB, so its levels are filtered in linear light, not on the
    encoded values (which would darken them);
  - `Normal`, normal maps: its levels are decoded, averaged and renormalised.

  A view would share its texture's mips, and one chain cannot be right for
  colour and for data, so no form is a view of another. Two materials naming
  one texture in one form share its upload; a texture read in two forms (rare)
  has two. It is `wanted = Dependency`: only a texture a material needs has a
  copy.
- `gpu_material_sync` uploads a material's uniforms and builds its bind group
  against the layout the lit pipeline binds for its variant, binding the views
  of its textures' copies in the form each slot reads (`needs`: colour maps
  sRGB, the normal map as normals, other data maps linear). It runs after the textures; releasing it gives back
  its bind group and buffer, never a texture.

The three run by the runner are made off the frame on the GPU. None attaches anything to an entity: a GPU copy belongs to its asset, not to
the entities naming it.

The glyphs of UI text are made resident by `glyphs_on_gpu`, a `DataSystem` that
is not a residency: a glyph is not an asset.

## One asset, from file to device

<figure class="kp-steps">
<div class="kp-figure-frame">

{{#include ../images/residency/reach-the-device.svg}}

</div>
<ol class="kp-steps-text">
<li><strong>A name.</strong> An entity's <code>UiImage</code> holds the image's uuid. Nothing of the file is in memory yet.</li>
<li><strong>Decoded off the frame.</strong> The resolver asks the asset service; the <code>loading</code> family decodes the file away from the frame, and the <code>CpuTexture</code> lands in the asset store at a frame boundary.</li>
<li><strong>Made resident.</strong> At <code>PreExtract</code>, <code>image_on_gpu</code> asks its store to ensure the image. Nothing is kept under its uuid, so the residency places it in the atlas; the store keeps the rect beside the copy it was made from.</li>
<li><strong>Read, and kept.</strong> The UI lane samples the atlas at that rect. Later frames find the same copy and upload nothing.</li>
<li><strong>The file changes.</strong> The reload puts a new copy in the asset store under the same uuid. The store sees another copy: it makes the image again and releases the old rect.</li>
<li><strong>Refused.</strong> The atlas has no room. It is built again, once in that run, from the images in use; an image that still does not fit is logged once and waits until an image in use goes away. The last good rect of an image too large for any atlas stays.</li>
</ol>
</figure>

## When residencies run

A residency runs as a `DataSystem` in the `PreExtract` phase: after the game's
update and the hierarchy fix-ups, before the Flows project the world and before
any agent runs. Whatever a lane draws this frame was made resident this frame.

<div class="kp-figure-frame">

{{#include ../images/residency/in-the-frame.svg}}

</div>

`register_residency!` (`khora-data/src/residency/mod.rs`) writes the
registration:

```rust
register_residency!(name = ImageOnGpu::NAME, run = image_on_gpu_system);
register_residency!(
    MaterialOnGpu,
    wanted = Named,
    after = [TextureOnGpu::NAME],
    off_frame = Gpu
);
```

It submits a `DataSystemRegistration` in `TickPhase::PreExtract`, with the role
`Upkeep` (it runs whichever families are on), ordered after `asset_reload` and
`asset_resolver` and after whatever `after` names, watching the components
`observes` names. Those two run first in the phase for a reason:

- `asset_reload` replaces the copies of every asset whose file changed, so a
  changed asset reaches the device the frame its new copy landed;
- `asset_resolver` stores the copies the references written since its last
  run (`AssetRef<Mesh>`, `AssetRef<Box<dyn Material>>`, a UI font or image) name, so a residency sees
  this frame's copies.

The copies they read are already there. A decode filed off the frame lands at
the frame's very first phase, `Boundary`, where `asset_intake` takes the decoded
assets into the service and the asset store, before the simulation and well
before `PreExtract`. Inside `PreExtract`, the systems run in the order their `runs_after` lists
give, ties broken by their `order_hint` and then their name: `asset_reload`
(hint −6), then `asset_resolver` (−5), then the residencies (0), with
`gpu_material_sync` after `gpu_texture_sync`. A `runs_after` naming a system of
another phase is ignored: phases already order those.

A residency needs its device: without a `GraphicsDevice` in the runtime (a
headless run), each returns at once and makes nothing.

## How a residency is fed

A residency reads two things, and writes only its store.

**The assets.** Its sources are the CPU copies in the `AssetStore`, one per uuid.
A copy is an `AssetHandle`, a shared pointer: two handles are the same copy only
if they point at the same value. The reload never edits a copy in place; it
stores a new one under the same uuid. That is what lets a store tell "already
made" from "changed".

**What arrived.** Every `Assets<T>` keeps a journal of the copies that arrive:
each insert is an arrival `Landed` (a uuid it did not hold) or `Replaced`, each
removal an arrival `Gone`. A reader names itself and reads, with
`arrivals(reader)`, what arrived since its last read; a reader that is new, or
fell behind the journal's 4 096 entries, reads `Resync` instead and looks at the
whole store. Whoever writes a store tells its readers by writing it: the
resolver, the intake of what was decoded, the reload.

### The runner

A residency registered with `register_residency!(R, wanted = …, after = [...])`
is run by one generic `DataSystem` body, `run_residency::<R>`
(`khora-data/src/residency/runner/`). It keeps what it knows beside the copies,
in the asset store (`AssetStore::ledger::<ResidencyLedger<R>>()`):

- **`MadeFrom`**: for each copy, the **generation** of the source it was made
  from and of each dependency's device copy. The store gives every value it
  inserts a generation it never gives again (`Assets::generation`); the same
  value stored again keeps its own. A record holds no handle, so it keeps no copy
  alive.
- the copies **retired** this frame, released at the next `Maintenance`;
- the copies **superseded**: replaced by a newer one, each kept with what it
  was made with until no copy is made with it any more;
- the uuids a dependent residency **asked** for.

`wanted` says which sources get a copy: `Named`, what a component, a resource or
a script field names (a mesh); `Dependency`, what another residency's sources
depend on (`Asset::dependencies`), made by the residency of that kind. `after`
orders the runs, so a dependent runs after what it depends on.

Each run takes, once each, the uuids whose copy may differ from its source: the
sources that landed, were replaced or went; the dependents of a dependency's
copy made again or taken off; the copies refused before; for a `Named`
residency, the stored sources without a copy named again. For each:

- **no source** → the copy is retired;
- **a `Dependency` source nothing depends on** → its copy, if any, is retired;
- **a dependency without its device copy** → the copy is retired, the
  dependency asked for, and the copy waits: the dependency's arrival wakes it;
- **current** (same generations, copy held) → nothing;
- otherwise `make`. The new copy replaces the old one, which is superseded.

### A replaced copy stays until its dependents are remade

A copy replaced by a newer one is **superseded**, not retired. The copies made
with it (a material on a texture, a derived form on its base) stay in the
store, still bound to it, and are drawn as they were; the new copy's arrival
wakes them, and each is made again on it. Nothing ever shows a frame without a
copy it had: the old pair is drawn until the new pair is whole.

At `Maintenance`, a superseded copy is released once no copy was made with it:
none held, none in flight, none itself superseded (a superseded copy keeps what
it was made with). Residencies release in reverse order, dependents first, so a
dependency goes in the maintenance its last dependent goes in. A dependent whose
remake is refused keeps its old copy, and that copy keeps its old dependency,
until it is made again or goes.

A copy whose source is gone, that nothing wants, or that is evicted is
**retired** instead: there is nothing to remake its dependents on, so they are
taken off with it.

### Forms: several copies of one source

One source can need more than one copy on a device: a texture read as colour
(sRGB), as data (linear) and as normals. Each is a
**form** of the residency (`type Form`, an enum implementing `Form`: its `BASE`,
`ALL` and a `label` per form, the base's empty). A residency of one copy per
source says `type Form = ()`.

- The base form's copy is kept under the source's uuid; any other form's under
  `AssetUUID::form_of(source, label)`, a stable uuid of its own. A reader looks
  a copy up by that uuid, like any other.
- A dependent names the form it needs in `needs` (`Needed::in_form(kind, uuid,
  label)`); by default it needs each of its source's dependencies in its base
  form. Only a form something needs is made, and it goes when nothing needs it.
- A form `derives` from another of the same source (a view of the base copy,
  for instance) is made on that copy, by `derive(base, form, target)`: it waits for it,
  is made after it in the same run on the frame, or once it has landed off the
  frame, and goes with it. Whether a form derives can depend on the device
  (`derives(form, runtime)`); one that does not is made by `make`, from its
  source, as a copy of its own.
- A source replaced remakes every form of it; a source gone takes them all off.

### Copies made off the frame

Writing a copy to a device takes time, and the frame does not have to wait for
it. A residency made off the frame implements `MadeOffFrame`: it names the
device it is made on (`type Device`, a `CopyDevice` such as `Gpu`) and builds
its target from what that device's kind of work reaches (`copy_target(reach,
copies)`; for the GPU, `GpuReach`: the device, the pipeline system and the
shared samplers). It is registered with `off_frame = Gpu`. When the runtime
holds that device's copy channel (`Channel<CopyRequest<Gpu>>`, the SDK installs
it):

1. the runner, instead of `make`, files a `CopyRequest` on the device's channel
   (the uuid, the source's generation, the dependencies' copies, and the
   residency's own make), once per generation: the copy in flight is remembered
   beside the others in the ledger;
2. that device's kind of work makes it, under the budget the DCC lends to the
   `loading` family, and stages a `MadeCopy` under a lease that holds while the
   source keeps its generation;
3. at a frame's boundary, `residency_intake` lands it if it is still the copy in
   flight and its source and dependencies are still those it was made from. The
   copy it replaces is superseded.

The kind of work belongs to the device's domain, not to `loading`: the GPU's is
`GpuCopyWork`, registered from `khora-lanes/src/render/gpu_copy_work.rs` (see
[Add a family](../how-to/add-a-family.md#kinds-of-work-added-by-registration)).
`loading` names no device; a request carries the make of its residency, so the
kind looks nothing up. The kind makes nothing until the runtime holds all it
reaches: the requests wait in its mailbox.

A copy made off the frame **chains** what waits on it. One unit of the kind is a
pass: the filed copy, then every copy linked to it (made with it, or waiting on
it), in any residency made on the same device, whose other dependencies are
current in the store. Each copy made in the pass gets a `Ticket` and is parked
until it lands (`PendingCopies`); a copy chained on it records the ticket in
place of a generation, and its make reads it through `Copies`, which resolves a
ticket to the parked copy and any other uuid to the store. The pass is staged
as one batch under the filed copy's lease and lands in order at one boundary:
each ticket resolves to the generation its copy landed with, and a copy chained
on one that did not land is retired and asked again. A texture repainted and
every material binding it therefore swap at one boundary, one frame from the
image's arrival. Only copies on the pass's own device are chained (two devices
may share a class). The runner, for its part, does not file a copy while one of
its dependencies is being made again: the copy it holds stays bound until the
pass or the arrival remakes it. A dependency whose last make the device refused
is not being made again: its refusal wakes the copies linked to it, which are
made on the copy it holds, the one drawn.

Until a copy lands the frame keeps drawing the copy it has. A copy whose lease
broke, or that is stale when it lands, is retired, released at the next
maintenance, and made again from what is there now; a refused one is tried again
on the next run. A residency not made off the frame (the UI image atlas, which
the frame locks), or a runtime without its device's channel, makes its copies on
the frame as above.

A copy retired (its source gone, evicted) takes every copy made on it with it,
at once, in every residency depending on it: none stays bound to a copy the
maintenance releases, even while its own residency does not run. A copy
replaced keeps them, superseded, until they are made again on the new one.

The mesh and material residencies work per asset, never per entity:

- a mesh or material that **landed or was replaced** is made, or made again,
  on the GPU under its uuid; one stored again unchanged (the same handle) is not
  made twice. The GPU copy it replaces is superseded;
- one **gone** from the store leaves the GPU: its GPU copy is retired, though
  an entity may still name it;
- on a **resync** the arrivals were lost, and the residency restores the
  truth instead of replaying them: it makes resident every uuid an `AssetRef<Mesh>`
  or `AssetRef<Box<dyn Material>>` names whose CPU copy is in the store (read by one query of the
  references, on that rare path only), brings every resident GPU copy in line
  with its CPU copy (made again if it changed, retired if it went), forgets
  every uuid it remembers that left the store, and makes nothing else. A copy
  the eviction freed because nothing names it stays freed;
- a material whose textures have no GPU copy yet **waits**: it asks the texture
  residency for each, in the form its slot reads, and a copy that lands wakes
  the materials waiting on it and only those. A texture repainted is uploaded
  once and remakes every material binding it, which keep drawing their old
  copies until then;
- a build the device refuses half way gives back the buffer it made, never a
  texture, and is tried again on the next run.

**The references.** One case no arrival covers: a GPU copy evicted because no
reference named it (see [Eviction](#eviction)), whose CPU copy stays in the
store. The runner of a `Named` residency reads the references written since its
last run (every holder's `Changed<…>`, and the script-declared fields), and what
the values that landed since name; while a stored source has no copy, it also
reads the resources, which have no change ticks. Each is closed over what the
stored values name. An evicted source named again is made resident again, as for
an undone delete or a respawn. The material residency observes
`AssetRef<Box<dyn Material>>` the same way.

`image_on_gpu` collects, each frame, the textures every `UiImage` names.

So a mesh that lands is uploaded at the next `PreExtract`, once for every entity
naming it, and a frame where nothing arrived and no reference changed costs a
read of an empty journal. When a mesh or a material changes, the reload replaces
its copy in the store; the next residency run reads that arrival and uploads the
new copy, and the entities, which hold only the uuid, draw it.

## The store: made once per copy

`Resident<R>` (`khora-core/src/residency/mod.rs`) is the store of one residency:
for each asset uuid, one resident and the copy of the source it was made from (a
clone of its handle, so that copy stays alive and no later copy can be mistaken
for it).

<div class="kp-figure-frame">

{{#include ../images/residency/ensure.svg}}

</div>

| Call | Does |
|---|---|
| `ensure(key, source, target)` | returns the resident made from this copy, making it on `target` if the entry was made from another copy or none; a new resident replaces the stale one, which is released |
| `get(key)` | the resident kept under `key`, whatever copy it was made from |
| `insert(key, resident)` | keeps a resident placed by hand, with no copy behind it: the next `ensure` makes it again from its source |
| `evict(key, target)` | removes the resident and releases it |
| `evict_all(target)` | removes every resident and releases each, for a target made again whole |
| `source(key)` | the copy the resident under `key` was made from; none for one placed by hand |

Hot reload is the store's job, not each residency's: a residency only says how to
make and release. A lane reads a residency's store as an input of its own, a
`#[resident]` field of type `&'f Resident<R>`, which its contention declares as a
read (see [Agents and Lanes](./agents-and-lanes.md)); the store is then a runtime
resource. The UI lane reads the atlas through the `UiImageAtlas` resource, which
holds the store.

## Refusals and retries

A device can say no: out of memory, a size it does not support, an atlas full. A
residency never panics on that and never substitutes a placeholder. It says
no in a `ResidencyError` (the residency's name and the reason in words) and the
caller decides what is kept.

| What is refused | What happens |
|---|---|
| An image the atlas has no room for | The atlas is built again from the images in use, at most once a run (see below). An image the rebuilt atlas still has no room for is left out, logged once as a warning, and tried again once an image in use then goes away or is replaced. |
| An image larger than an empty atlas | No rebuild could hold it, so none is made. Its last good copy is drawn instead, across rebuilds. The refusal is logged once; a new copy is tried on the next frame. |
| A mesh's vertex buffer | The mesh has no GPU copy, logged as an error. The next frame tries again; once the device accepts, the mesh is uploaded under its uuid. A replaced mesh refused keeps its last good GPU copy meanwhile. |
| A mesh's index buffer | The same, and the vertex buffer already made for it is given back to the device first. |
| The material sampler | Made at boot on the app's device (`SharedSamplers`), shared by every material. Without it no material is made off the frame, nor on it. |
| A texture's upload or view | The texture has no GPU copy, logged as an error, and the materials needing it wait; the next run tries again. |
| A material's buffer, layout or bind group | That material is not uploaded this run, after a logged error, and the buffer its build made is given back. The next run tries it again; a replaced material keeps its last good GPU copy meanwhile. |

What is *missing* is not a refusal. A material whose textures are not decoded yet
waits, with no warning, until they land. A mesh with no material reference is
not drawn by the lit lanes: there is no default material.

## Eviction

A resident costs device memory for as long as it is kept. The meshes and
materials are released by the **`AssetEviction`** service
(`khora-data/src/gpu/eviction/`), ticked by the `asset_eviction` DataSystem in
`Maintenance`, at the end of the frame:

- **Retired** residents — the copies a residency took out because their
  asset went — are freed at its next tick, at the end of the frame, after the
  render that may still read them, each through its residency's `release`.
  **Superseded** ones — replaced by a newer copy — are freed at the first tick
  no copy is made with them any more. None is leaked.
- **Unwanted** copies are freed up to 16 a frame, so a burst of despawns spreads
  its teardown over several frames. For a `Named` residency, a copy nothing names
  (`NamedSet::scan`: the components, the resources, the script fields, and what
  the stored values they name name in turn; a mesh made in code included); for a
  `Dependency` residency, a copy no other copy depends on. The residencies are
  visited dependents first, so a dependency is freed once nothing binds it.
  Retired residents do not count against the 16. A copy waiting or refused that
  nothing wants any more is forgotten, so it holds its dependencies no longer.
- The materials still have their own path, until they move to the runner.

A despawned entity whose page is not compacted yet keeps no asset alive: the query
eviction uses skips orphan rows. Eviction removes only what nothing references,
so it never changes what the game shows; a reference naming the asset again
makes it resident again (see [How a residency is fed](#how-a-residency-is-fed)).

### The UI atlas: rebuilt, never freed rect by rect

The UI atlas packs rects one after the other and cannot free one: `release` of
an `ImageOnGpu` gives nothing back, and the rect of a replaced or no longer shown
image is left unused. That room comes back when the atlas runs out of it. The
first image of a run that does not fit makes `image_on_gpu` build the atlas
again, as the glyph atlas does.

One rule says what the atlas draws. An image is **in use** when a live
`UiImage` names it, whether or not the asset store holds a copy of it. For each
image in use, the copy drawn is its current copy when that copy fits an empty
atlas, and otherwise its **last good copy**: the one it was left out with, else
the one its rect was made from. The last good copy also stands in while the
store holds no copy, as while a reload decodes. An image with neither draws
nothing. The rebuild:

1. chooses the copy each image in use draws, before anything is evicted;
2. makes a fresh texture, evicts every rect of the old atlas, and destroys the
   old texture and its view. The UI lane sees the new view and binds it in place
   of the old;
3. uploads the chosen copies into the fresh texture, in the order the world
   names the images, each at a new rect;
4. leaves out the images it has no room for, each with the copy it tried: that
   copy stays its last good copy, so a current copy too large for any atlas
   never replaces it. They are logged once, and not tried again, nor the atlas
   rebuilt, until an image drawn then goes away or draws another copy: only that
   makes room. A new current copy that fits is tried at once.

A run rebuilds the atlas at most once, however many images it refuses. An image
larger than an empty atlas never causes a rebuild.

## Write a residency

1. Implement `Residency` for a unit type: its `NAME` (its DataSystem's name),
   its `DEVICE`, its source (an `Asset`), its resident (`Stored`) and target,
   `target`, `make` (fallible: `ResidencyError::refused`, or `no_room` when
   `reclaim` may help) and `release`.
2. Register it: `register_residency!(MeshOnGpu, wanted = Named);`, with
   `after = [Other::NAME]` when its sources depend on another residency's.
3. Readers look its copies up in the asset store, `Assets<R::Resident>`, by
   uuid (`AssetUUID::form_of` for a form other than the base). The runner
   makes, remakes, retires and evicts them.
4. When a source needs several copies, give the residency a `Form` enum, and
   `derives` for a form made from another; a dependent names the forms it needs
   in `needs`.

`MeshOnGpu` (`khora-data/src/residency/mesh_on_gpu.rs`) is the example to copy.

## Under the hood

**Notation.** For one residency *R* and one key *k*, write *A_t(k)* for the copy the
asset store holds at frame *t*, and *S(k)* for the copy the store's entry was made
from (⊥ when the entry is absent, or placed by hand). Copies compare by identity:
*a = b* when both handles point at one value.

**Invariant.** After `ensure(k, a)` returns `Ok(r)`, the entry under *k* is
*(a, r)*: *S(k) = a* and *r* is the value `make(a)` returned. After it returns
`Err`, the entry is what it was before the call.

**Theorem (one make per copy).** Let `ensure(k, ·)` be called with copies
*a₁, a₂, …, aₙ*, and let every `make` succeed. Then `make` is called exactly once
per maximal run of equal consecutive copies, and `release` once per make after the
first.

*Proof.* By the invariant, after the call with *aᵢ*, *S(k) = aᵢ*. The call with
*aᵢ₊₁* makes nothing when *aᵢ₊₁ = aᵢ* (the first branch returns the kept
resident), and otherwise calls `make` once, inserts *(aᵢ₊₁, r)* and releases the
resident it replaced. The first call finds no entry and makes once, releasing
nothing. Counting the changes of value along the sequence gives the result. ∎

A failed `make` leaves the entry as it was, so the theorem holds on the successful
calls: a refused copy is tried again on the next call with the same copy, and
nothing is released.

**On the runner.** The same theorem holds with generations in place of
identities: a copy is made again only when its source's generation, or one of
its dependencies' copies', is not the one `MadeFrom` recorded, and a refusal
leaves the record and the held copy as they were.

**Bounds.** A frame's eviction frees every resident retired since its last tick,
plus at most *m* = 16 orphans. With no new orphan, a burst of *N* orphans is freed in
⌈*N / m*⌉ frames. A mesh shared by *E* entities costs one upload, not *E*: the
cache is keyed by the asset's uuid, and a run makes each uuid at most once,
however many arrivals name it. A run's work is in the arrivals it reads, the
references changed since its last run and the copies refused before: with none,
it visits no entity and no asset.

**Rebuilds of the UI atlas.** Let *U_t* be the set of pairs (uuid, copy drawn) of
the images in use at run *t*, and *L_t* the images left out after it. Run *t* rebuilds the atlas at
most once: the flag set by the first rebuild turns every later refusal of that
run into a left-out image. With *L_{t−1}* ≠ ∅, run *t* rebuilds for it only when
*U_{t−1}* ⊄ *U_t*, that is when an image in use went away or draws another copy, and
otherwise only when a copy not left out finds no room. So with a fixed *U*, the
atlas is rebuilt at most once in a row of runs, however long: after it, every
image is placed or left out, and neither retries. The rect an image is drawn
from always lies in the texture made by the last rebuild: a rebuild evicts every
rect before it places any, and it chooses the copies before it evicts, so no
last good copy is lost with the rects.

**Why a retired copy is not freed at once.** The residencies run in `PreExtract`,
and a copy they retire may still be read by commands recorded before. Freeing it
at the frame's `Maintenance` tick, after the frame's render, keeps every
command's buffers alive for as long as it reads them; the render of the frame
looks the uuid up and reads the new copy.
