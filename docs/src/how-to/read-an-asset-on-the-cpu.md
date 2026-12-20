# Read an asset on the CPU

This guide shows you how to **read an asset's values on the CPU** — a mesh's
vertices, a texture's pixels, a sound's samples — from a system, a flow or a lane,
without the engine dropping those bytes under you.

**Prerequisites:** you know how a reference names an asset
([Assets](../concepts/assets.md)) and how a residency copies one to a device
([Residency](../concepts/residency.md)).

## Why you declare it

Once every device copy an asset needs is made, the engine **sheds** the CPU
copy's bytes: the texture lives on the GPU, its pixels leave main memory. Its
generation is kept, so nothing is made again; a residency that needs a new copy
later asks the bytes back, and they are read again from the file (or rebuilt from
the local source carrying them) under the same generation.

A system that reads those bytes on the CPU must say so, or it would find the
copy empty. It declares a **CPU reader**: the asset kind it reads, and which of
its values.

## Step 1 — Declare the reader

Beside the system, submit one `CpuReaderRegistration`
(`khora-data/src/assets/cpu_reader_registration.rs`):

```rust
use khora_core::renderer::api::gpu_scene::Mesh;
use khora_data::assets::CpuReaderRegistration;
use khora_data::residency::Wanted;

// Collision tests read the vertices of every mesh an entity names.
inventory::submit! {
    CpuReaderRegistration::of::<Mesh>("collision_mesh", Wanted::Named)
}
```

`wanted` says which values it reads, as a residency says which sources it copies:

| `wanted` | The bytes kept |
|---|---|
| `Wanted::Named` | of every value something names |
| `Wanted::NamedBy(&["Holder"])` | of the values the listed reference holders name |

Prefer the narrowest: `NamedBy` keeps only what those holders name, and every
other value of the kind still sheds its bytes.

## Step 2 — Read through the store

Read the value as before, from the asset store:

```rust
let meshes = store.store::<Mesh>();
let meshes = meshes.read_recovered();
if let Some(mesh) = meshes.get(&uuid) {
    // the vertices are here
}
```

`get` answers `None` for a value whose bytes were shed: a value your reader does
not declare (a mesh only a residency reads), or one that is not loaded yet.
Handle it as "not loaded".

## Check it worked

- The readers the engine declares are the examples: editor picking (`Mesh`,
  `khora-editor/src/picking.rs`), the audio flow (`SoundData`,
  `khora-data/src/flow/audio.rs`), the image-based lighting bake (`CpuTexture`
  named by an `EnvironmentMap`, `khora-data/src/ecs/systems/ibl_bake.rs`) and the
  `simple_unlit` lane (`Box<dyn Material>`).
- A test: name an asset, let a residency make its copy, run a maintenance tick of
  `AssetEviction`, and read it — with your reader declared, `get` still finds it;
  without, `is_shed` is true.

A value made in code (`add_asset`), or one your game stored itself, is never
shed: only a value read from a file or a local source can be put back as it was.
