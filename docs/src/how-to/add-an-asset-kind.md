# Add an asset kind

This guide shows you how to **add an asset kind**: a sort of file the engine does
not know yet (a heightmap, a dialogue, a loot table) that it then finds, loads,
keeps, saves and frees as it does its own meshes and textures.

You write what is particular to your kind, a value type and how to read it, and
you register it. No list of kinds is edited anywhere: everything the engine does
with an asset, it does through these registrations.

**Prerequisites:** you have read [Assets and the VFS](../concepts/assets.md). The
example is a heightmap: a grid of heights and the texture its ground is painted
with. It is the code of a test,
`crates/khora-sdk/tests/it/kind_of_a_game.rs`, written with the SDK's paths alone:
it works the same from a game's Rust and from the engine's own crates.

## What a kind is made of

| You write | What it brings | Needed |
|---|---|---|
| `register_asset_kind!` | the kind's name: its files are indexed, a tool shows them, a script can name one | always |
| the value type, `Stored` + `Asset` | what a file holds once read, and the assets it needs | always |
| `AssetValueRegistration::of::<A>()` | the value lands in the asset store, reloads when its file changes, and goes once nothing names it | always |
| an `AssetDecoder` + `DecoderRegistration` | bytes become the value | when it comes from files |
| `register_asset_ref!` | an entity holds a reference to one, saved with the scene | when an entity names it |
| a `Residency` | a copy on a device | when a device reads it |
| a `CpuReaderRegistration` | its bytes stay in memory for a system of yours | with a residency, when the CPU reads it too |

## Step 1 — Name the kind

```rust
khora_sdk::khora_core::register_asset_kind!(
    /// The ground's relief: the project's `*.heightmap` files.
    pub const HEIGHTMAP = "heightmap", icon = Image, plural = "Heightmaps"
);
```

The name is the extension of your files, in lowercase ASCII: `hills.heightmap` is
of the kind `heightmap`. The other keys are optional:

- `ergon = "Heightmap"` lets a script hold one, under that type name;
- `icon` is one of the editor's icons (`Icon`); without it the editor shows a box;
- `plural` is the word the asset browser lists several under; without it, the
  name with an `s`.

The engine refuses to start on a name or an Ergon name declared twice, a name not
in lowercase, a name another kind's extension or a file of no asset already uses
(`png`, `bin`), an Ergon name the language already holds (`int`, `Entity`,
`Vec3`) and one a component or an event of the engine holds (`Transform`,
`Touched`).

## Step 2 — Write the value

```rust
/// A grid of heights, and the texture the ground is painted with.
#[derive(Debug, Clone, PartialEq)]
pub struct Heightmap {
    pub columns: usize,
    pub heights: Vec<f32>,
    pub ground: AssetUUID,
}

impl Stored for Heightmap {}

impl Asset for Heightmap {
    const KIND: AssetKind = HEIGHTMAP;
    type LocalSource = NoLocalSource;

    /// A heightmap is not drawn without its ground texture.
    fn dependencies(&self, out: &mut Vec<NamedAsset>) {
        out.push(NamedAsset::asset(self.ground, kinds::TEXTURE));
    }
}

khora_sdk::inventory::submit!(AssetValueRegistration::of::<Heightmap>());
```

- **`dependencies`** lists every asset the value names. The engine loads them once
  the value has landed, and keeps them while it lives. One left out is not loaded.
- **`LocalSource`** is a value a reference can carry itself, with no file: an
  entity's cube is a few parameters in the scene, not a mesh file. Most kinds have
  none: `NoLocalSource`. `ProceduralMesh` (`khora-data/src/assets/procedural_mesh.rs`)
  is the example to copy for one that does: it implements `LocalSource` and
  `SavedLocalSource`, and submits a `LocalSourceRegistration`. Its values come from
  a project file: `LocalSource::build` returns an error for those it cannot build,
  or that would cost too much, and `SavedLocalSource::problems` names the field, so
  the inspector shows the reason.

## Step 3 — Read the files

A decoder turns a file's bytes into the value; [Add an asset
decoder](./add-an-asset-decoder.md) writes one. Register it under the kind's name:

```rust
khora_sdk::inventory::submit! {
    DecoderRegistration {
        kind: HEIGHTMAP,
        register: |service| {
            service.register_decoder::<Heightmap>(HEIGHTMAP.name(), HeightmapDecoder);
        },
        dependencies_of: Some(heightmap_dependencies),
    }
}
```

`dependencies_of` reads what a *file* names, for the project's index, before
anything loads it; the `dependencies` of step 2 are what a loaded *value* names.
Give both the same assets, or `None` when your files name nothing.

Two decoders for one kind stop the engine at start.

## Step 4 — Let an entity name one

```rust
khora_sdk::khora_data::register_asset_ref!(
    Heightmap,
    domain = Render,
    default = AssetRef::<Heightmap>::Asset(AssetUUID::default()),
);
```

`AssetRef<Heightmap>` is then a component, saved under that name. `domain` is the
semantic domain of whoever reads it, and `default` the reference a new one starts
with in the editor.

```rust
let hills = AssetUUID::new_v5("terrain/hills.heightmap");
world.spawn((Transform::identity(), AssetRef::<Heightmap>::Asset(hills)));
```

Nothing more loads it: naming it is enough, and the value lands in the store a few
frames later.

A kind only fields hold (a font in a text, a sound in a source) needs no such
component: an `AssetRef<A>` in a field of a component is found there. A value
built in code enters the store with `GameWorld::add_asset`, which returns the
reference naming it; it lasts for the session, and no save writes it.

## Step 5 — Read the value

A system, a Flow or a residency looks the value up by uuid, and finds nothing
until it has landed:

```rust
let heightmaps = world.assets().store::<Heightmap>();
let held = heightmaps.read_recovered();
if let Some(heightmap) = held.get(&hills) {
    // the heights are here
}
```

**For a device**, write a [residency](../concepts/residency.md#write-a-residency):
it makes the device copy when the value lands, remakes it when it changes, and
frees it. Once every device copy is made, the engine may drop the value's bytes; a
system that reads them on the CPU declares itself first
([Read an asset on the CPU](./read-an-asset-on-the-cpu.md)).

## In the editor

There is nothing to write. The kind has its row in the asset browser. A file of it
dropped into the scene makes an entity naming it; dropped on an entity, or chosen
with *Assign to selected*, it gives that entity the reference. In the Inspector,
the reference is a slot listing the project's files of the kind. Opening a file
opens the system's application for it.

A kind that does something else (a prefab is instantiated, a scene opened)
declares it with an `AssetKindEditor`, in `khora-editor/src/asset_kinds/`.

## Check it worked

Follow one file through its whole life, as the example's test does:

1. spawn an entity naming it: the value and what it depends on land in the store;
2. save the scene and load it back: the reference is there;
3. despawn the entity: the value goes (after 30 seconds, or at once with a
   `LivenessConfig` of your own).

```bash
cargo t -p khora-sdk kind_of_a_game
```

| What you see | Why |
|---|---|
| the file is not in the asset browser | its extension is not the kind's name |
| the value never lands, and a warning gives its uuid | the file could not be read or decoded: the warning says why |
| the value never lands, and nothing is said | no entity, resource or pin names it, or `AssetValueRegistration` is missing |
| `add_asset` returns `UnregisteredAsset` | the same registration is missing |

## Related

- [Assets and the VFS](../concepts/assets.md): identity, references, reload and
  what stays in memory.
- [Add an asset decoder](./add-an-asset-decoder.md): sniffing, limits and the
  trust of a file.
- [Residency](../concepts/residency.md): copies on a device.
